//! Local, request-level output throughput. No proxy, hooks, transcript text,
//! session IDs or file paths are needed by the WebView.
mod claude;
mod codex;
mod source;

use std::collections::HashMap;

use chrono::{DateTime, Duration, Local, Utc};
use serde::{Deserialize, Serialize};
use toprail_core::AgentId;

pub use source::SpeedCache;

const MIN_OUTPUT: u64 = 200;
const MAX_ELAPSED_MS: u32 = 10 * 60 * 1000;
const MAX_TPS: u64 = 10_000;
const RECENT: usize = 24;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeedRange {
    Today,
    Week,
    Month,
}

impl SpeedRange {
    fn cutoff(self, now: DateTime<Utc>) -> i64 {
        match self {
            Self::Today => {
                let local = now.with_timezone(&Local);
                let midnight = local.date_naive().and_hms_opt(0, 0, 0).unwrap();
                midnight
                    .and_local_timezone(Local)
                    .earliest()
                    .map(|v| v.timestamp_millis())
                    .unwrap_or_else(|| {
                        midnight
                            .and_local_timezone(*local.offset())
                            .unwrap()
                            .timestamp_millis()
                    })
            }
            Self::Week => (now - Duration::days(7)).timestamp_millis(),
            Self::Month => (now - Duration::days(30)).timestamp_millis(),
        }
    }
}

#[derive(Debug)]
struct Sample {
    agent: AgentId,
    model: String,
    // Only for de-duplicating forked conversations and copied archives in memory.
    key: String,
    at: i64,
    output: u64,
    generation: Option<u32>,
    request: Option<u32>,
}

impl Sample {
    // Forks and old archives can contain an earlier block of the same
    // response. Prefer the completed output, then richer timing information.
    fn completeness(&self) -> (u64, i64, Option<u32>, Option<u32>, &str) {
        (
            self.output,
            self.at,
            self.generation,
            self.request,
            &self.model,
        )
    }

    fn new(
        agent: AgentId,
        model: &str,
        key: String,
        output: u64,
        at: i64,
        request_start: Option<i64>,
        generation_start: Option<i64>,
    ) -> Option<Self> {
        let model = model.trim();
        if output < MIN_OUTPUT
            || model.is_empty()
            || model.len() > 256
            || matches!(model, "<synthetic>" | "unknown")
            || at <= 0
        {
            return None;
        }
        // Reject batched writes, stale turns and out-of-order timestamps.
        // Never divide a session's lifetime (including user idle time) into tokens.
        let duration = |start: i64| {
            let ms = u32::try_from(at.checked_sub(start)?).ok()?;
            (ms > 0
                && ms <= MAX_ELAPSED_MS
                && output.saturating_mul(1000) <= MAX_TPS * u64::from(ms))
            .then_some(ms)
        };
        let request = request_start.and_then(duration);
        let generation = generation_start
            .filter(|start| request_start.map_or(true, |r| *start >= r))
            .and_then(duration);
        if request.is_none() && generation.is_none() {
            return None;
        }
        Some(Self {
            agent,
            model: model.to_owned(),
            key,
            at,
            output,
            generation,
            request,
        })
    }
}

#[derive(Debug, Serialize)]
pub struct SpeedReport {
    pub generation: SpeedBreakdown,
    pub request: SpeedBreakdown,
    pub updated_at_ms: i64,
    pub skipped_files: usize,
}

#[derive(Debug, Serialize)]
pub struct SpeedBreakdown {
    pub all: Option<SpeedStats>,
    pub models: Vec<ModelSpeed>,
}

#[derive(Debug, Serialize)]
pub struct ModelSpeed {
    pub agent_id: AgentId,
    pub model: String,
    pub stats: SpeedStats,
}

#[derive(Debug, Serialize)]
pub struct SpeedStats {
    pub count: usize,
    pub output_tokens: u64,
    pub average: f64,
    pub median: f64,
    pub p90: f64,
    pub recent: Vec<SpeedPoint>,
}

#[derive(Debug, Serialize)]
pub struct SpeedPoint {
    pub at_ms: i64,
    pub agent_id: AgentId,
    pub model: String,
    pub output_tokens: u64,
    pub duration_ms: u32,
}

#[derive(Clone, Copy)]
struct Timed<'a>(&'a Sample, u32);

impl Timed<'_> {
    fn rate(&self) -> f64 {
        1000.0 * self.0.output as f64 / f64::from(self.1)
    }
}

fn summarize(mut rows: Vec<Timed<'_>>) -> Option<SpeedStats> {
    let count = rows.len();
    if count == 0 {
        return None;
    }
    let mut output_tokens = 0;
    let mut elapsed = 0_u64;
    for Timed(sample, ms) in &rows {
        output_tokens += sample.output;
        elapsed += u64::from(*ms);
    }
    // Input is chronological. Only a small tail is ever sent over IPC.
    let recent = rows[count.saturating_sub(RECENT)..]
        .iter()
        .map(|Timed(s, ms)| SpeedPoint {
            at_ms: s.at,
            agent_id: s.agent.clone(),
            model: s.model.clone(),
            output_tokens: s.output,
            duration_ms: *ms,
        })
        .collect();
    rows.sort_unstable_by(|a, b| a.rate().total_cmp(&b.rate()));
    let median = (rows[(count - 1) / 2].rate() + rows[count / 2].rate()) / 2.0;
    Some(SpeedStats {
        count,
        output_tokens,
        average: 1000.0 * output_tokens as f64 / elapsed as f64,
        median,
        p90: rows[(count * 9).div_ceil(10) - 1].rate(),
        recent,
    })
}

fn breakdown(rows: &[&Sample], duration: impl Fn(&Sample) -> Option<u32>) -> SpeedBreakdown {
    let mut groups: HashMap<(&AgentId, &str), Vec<Timed<'_>>> = HashMap::new();
    let mut all = Vec::new();
    for sample in rows {
        if let Some(ms) = duration(sample) {
            let row = Timed(sample, ms);
            all.push(row);
            groups
                .entry((&sample.agent, &sample.model))
                .or_default()
                .push(row);
        }
    }
    let mut models: Vec<_> = groups
        .into_iter()
        .filter_map(|((agent, model), group)| {
            Some(ModelSpeed {
                agent_id: agent.clone(),
                model: model.to_owned(),
                stats: summarize(group)?,
            })
        })
        .collect();
    models.sort_by(|a, b| {
        b.stats
            .average
            .total_cmp(&a.stats.average)
            .then_with(|| a.model.cmp(&b.model))
            .then_with(|| a.agent_id.as_str().cmp(b.agent_id.as_str()))
    });
    SpeedBreakdown {
        all: summarize(all),
        models,
    }
}

fn report<'a>(
    samples: impl Iterator<Item = &'a Sample>,
    since: i64,
    now: i64,
    skipped_files: usize,
) -> SpeedReport {
    let mut unique = HashMap::new();
    for sample in samples.filter(|s| s.at >= since && s.at <= now) {
        let entry = unique.entry((&sample.agent, &sample.key)).or_insert(sample);
        if sample.completeness() > entry.completeness() {
            *entry = sample;
        }
    }
    let mut rows: Vec<_> = unique.into_values().collect();
    rows.sort_unstable_by(|a, b| {
        a.at.cmp(&b.at)
            .then_with(|| a.key.cmp(&b.key))
            .then_with(|| a.agent.as_str().cmp(b.agent.as_str()))
    });
    SpeedReport {
        generation: breakdown(&rows, |r| r.generation),
        request: breakdown(&rows, |r| r.request),
        updated_at_ms: now,
        skipped_files,
    }
}

#[cfg(test)]
mod tests;
