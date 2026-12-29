//! Each rollout may contain both a per-response usage record and a later
//! token_count snapshot. Prefer the former: tool execution can delay the latter.
use serde::Deserialize;
use serde_json::Value;
use toprail_core::AgentId;

use super::Sample;
use crate::common::parse_timestamp;

// Decode just timing and accounting fields. Skip large tool results and messages.
#[derive(Deserialize)]
struct Line {
    timestamp: Value,
    #[serde(rename = "type")]
    kind: String,
    payload: Payload,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Payload {
    #[serde(rename = "type")]
    kind: String,
    model: Option<String>,
    role: Option<String>,
    thread_settings: Option<Model>,
    collaboration_mode: Option<Mode>,
    item: Option<Item>,
    started_at_ms: Option<i64>,
    completed_at_ms: Option<i64>,
    response_id: Option<String>,
    usage: Option<Usage>,
    info: Option<Info>,
}

#[derive(Deserialize)]
struct Model {
    model: Option<String>,
}

#[derive(Deserialize)]
struct Mode {
    settings: Option<Model>,
}

#[derive(Deserialize)]
struct Item {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct Usage {
    output_tokens: u64,
}

#[derive(Deserialize)]
struct Info {
    last_token_usage: Option<Usage>,
    total_token_usage: Option<Usage>,
}

#[derive(Default)]
pub(super) struct Codex {
    model: String,
    start: Option<i64>,
    first: Option<i64>,
    last_output: Option<i64>,
    next_start: Option<i64>,
    cumulative: Option<u64>,
    awaiting_snapshot: bool,
}

impl Codex {
    fn reset(&mut self, start: Option<i64>) {
        self.start = start;
        self.first = None;
        self.last_output = None;
        self.next_start = None;
        self.awaiting_snapshot = false;
    }

    fn finish(&mut self, end: i64, output: u64, id: Option<String>, out: &mut Vec<Sample>) {
        let key = id
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("{}:{end}:{output}", self.model));
        if let Some(sample) = Sample::new(
            AgentId::Codex,
            &self.model,
            key,
            output,
            end,
            self.start,
            self.first,
        ) {
            out.push(sample);
        }
        self.reset(self.next_start);
    }

    pub(super) fn read(&mut self, data: &[u8], out: &mut Vec<Sample>) {
        let Ok(Line {
            timestamp,
            kind,
            payload: p,
        }) = serde_json::from_slice(data)
        else {
            return;
        };
        let Some(ts) = parse_timestamp(&timestamp).map(|t| t.timestamp_millis()) else {
            return;
        };
        match (kind.as_str(), p.kind.as_str()) {
            ("turn_context", _) => {
                if let Some(model) = p.model.or_else(|| p.collaboration_mode?.settings?.model) {
                    self.model = model;
                }
                self.start.get_or_insert(ts);
            }
            ("event_msg", "thread_settings_applied") => {
                if let Some(model) = p.thread_settings.and_then(|s| s.model) {
                    self.model = model;
                }
            }
            ("event_msg", "task_started" | "user_message") => self.reset(Some(ts)),
            ("event_msg", "task_complete" | "turn_aborted" | "context_compacted" | "error")
            | ("compacted", _) => self.reset(None),
            ("event_msg", "item_completed") => match p.item.as_ref().map(|i| i.kind.as_str()) {
                Some("UserMessage" | "user_message") => self.reset(Some(ts)),
                Some("Reasoning" | "AgentMessage" | "reasoning" | "agent_message") => {
                    self.awaiting_snapshot = false;
                    if let Some(start) = p.started_at_ms.filter(|n| *n > 0 && *n <= ts) {
                        self.first = Some(self.first.map_or(start, |prev| prev.min(start)));
                    }
                    self.last_output = Some(
                        p.completed_at_ms
                            .filter(|t| *t > 0 && *t <= ts)
                            .unwrap_or(ts),
                    );
                }
                _ => {}
            },
            ("response_item", "message") if p.role.as_deref() == Some("user") => {
                self.reset(Some(ts));
            }
            ("response_item", "message") if p.role.as_deref() == Some("assistant") => {
                self.awaiting_snapshot = false;
                self.last_output = Some(ts);
            }
            ("response_item", "function_call" | "custom_tool_call" | "reasoning") => {
                self.awaiting_snapshot = false;
                self.last_output = Some(ts);
            }
            ("response_item", "function_call_output" | "custom_tool_call_output") => {
                // Old logs sometimes flush the usage *after* the tool returns.
                // That tool belongs to neither decode time nor the next prompt.
                if self.last_output.is_some() {
                    self.next_start = Some(ts);
                } else {
                    self.start = Some(ts);
                }
            }
            ("token_usage_record", _) => {
                if let Some(model) = p.model {
                    self.model = model;
                }
                if let Some(usage) = p.usage {
                    self.finish(ts, usage.output_tokens, p.response_id, out);
                    self.awaiting_snapshot = true;
                }
            }
            ("event_msg", "token_count") => {
                let Some(info) = p.info else { return };
                let total = info.total_token_usage.map(|s| s.output_tokens);
                let previous = self.cumulative;
                if total.is_some() {
                    self.cumulative = total;
                }
                if std::mem::take(&mut self.awaiting_snapshot)
                    || (total.is_some() && total == previous)
                {
                    return;
                }
                // Never treat a session total as the output of one response.
                let output = info
                    .last_token_usage
                    .map(|s| s.output_tokens)
                    .or_else(|| total?.checked_sub(previous?));
                if let Some(output) = output {
                    // An orphan legacy snapshot after abort or with no new
                    // turn is not evidence of an additional response.
                    if self.start.is_none() && self.first.is_none() && self.last_output.is_none() {
                        return;
                    }
                    let end = if self.next_start.is_some() {
                        self.last_output.unwrap_or(ts)
                    } else {
                        ts
                    };
                    self.finish(end, output, None, out);
                } else if total.is_some() {
                    // A first cumulative value (or a reset counter) establishes
                    // a baseline, but must not lend its start to a later reply.
                    self.reset(self.next_start);
                }
            }
            _ => {}
        }
    }
}
