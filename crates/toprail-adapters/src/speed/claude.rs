//! Claude Code may write several content blocks with the same message ID and
//! cumulative usage. Their timestamps mark the END of each block, not TTFT.
use serde::Deserialize;
use serde_json::Value;
use toprail_core::AgentId;

use super::Sample;
use crate::common::parse_timestamp;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Value,
    id: Option<String>,
    request_ref: Option<String>,
    message: Option<Message>,
    api_block_index: Option<u32>,
    thinking_duration_ms: Option<i64>,
    is_sidechain: Option<bool>,
    is_api_error_message: Option<bool>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    output_tokens: u64,
}

#[derive(Default)]
pub(super) struct Claude {
    user: Option<i64>,
    request: Option<(String, i64)>,
    message: Option<Pending>,
}

struct Pending {
    id: String,
    start: Option<i64>,
    first: Option<i64>,
    at: i64,
    output: u64,
}

impl Claude {
    pub(super) fn read(&mut self, data: &[u8], out: &mut Vec<Sample>) {
        let Ok(line) = serde_json::from_slice::<Line>(data) else {
            return;
        };
        if line.is_sidechain == Some(true) {
            return;
        }
        let Some(ts) = parse_timestamp(&line.timestamp).map(|t| t.timestamp_millis()) else {
            return;
        };
        match line.kind.as_str() {
            "user" => {
                self.user = Some(ts);
                // A tool result can be flushed just after a newer api-request.
                if self.request.as_ref().is_some_and(|(_, at)| *at < ts) {
                    self.request = None;
                }
            }
            "api-request" => self.request = line.id.map(|id| (id, ts)),
            "assistant" if line.is_api_error_message == Some(true) => {
                self.user = None;
                self.request = None;
                self.message = None;
            }
            "assistant" => {
                let Some(m) = line.message else { return };
                let Some(id) =
                    m.id.or_else(|| line.request_ref.clone())
                        .filter(|id| !id.is_empty())
                else {
                    return;
                };
                let Some(model) = m.model else { return };
                if model == "<synthetic>" {
                    return;
                }
                if self.message.as_ref().map(|p| &p.id) != Some(&id) {
                    let start = self
                        .request
                        .take()
                        .filter(|(key, _)| Some(key) == line.request_ref.as_ref())
                        .map(|(_, at)| at)
                        .or(self.user.take());
                    self.message = Some(Pending {
                        id,
                        start,
                        first: None,
                        at: ts,
                        output: 0,
                    });
                }
                let Some(p) = &mut self.message else { return };
                // With thinking enabled the first block has a measured duration.
                // Without this signal, offer request throughput only, not a
                // fabricated time-to-first-token based on the end of the block.
                if line.api_block_index.unwrap_or(0) == 0 && p.first.is_none() {
                    p.first = line
                        .thinking_duration_ms
                        .filter(|n| *n > 0)
                        .and_then(|n| ts.checked_sub(n));
                }
                p.at = p.at.max(ts);
                if let Some(usage) = m.usage {
                    p.output = p.output.max(usage.output_tokens);
                }
                // Replace the provisional point when a later block arrives,
                // including when it was appended between two panel refreshes.
                if out.last().is_some_and(|s| s.key == p.id) {
                    out.pop();
                }
                if let Some(sample) = Sample::new(
                    AgentId::ClaudeCode,
                    &model,
                    p.id.clone(),
                    p.output,
                    p.at,
                    p.start,
                    p.first,
                ) {
                    out.push(sample);
                }
            }
            _ => {}
        }
    }
}
