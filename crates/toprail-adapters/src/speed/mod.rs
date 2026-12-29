//! Local, request-level output throughput. No proxy, hooks, transcript text,
//! session IDs or file paths are needed by the WebView.
mod claude;
mod codex;
mod source;

use std::collections::HashMap;

use chrono::{DateTime, Duration, Local, Timelike, Utc};
use serde::{Deserialize, Serialize};
use toprail_core::AgentId;

pub use source::{session_rate, SpeedCache};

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
    Calendar,
}

impl SpeedRange {
    fn cutoff(self, now: DateTime<Utc>) -> i64 {
        match self {
            Self::Today => toprail_core::usage::local_day_start(now).timestamp_millis(),
            Self::Week => (now - Duration::days(7)).timestamp_millis(),
            // Include the full local first day even across DST. The calendar
            // trims its leading partial week to exactly 26 displayed weeks.
            Self::Calendar => (now - Duration::days(183)).timestamp_millis(),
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
    fn first_ms(&self) -> Option<u32> {
        self.request?.checked_sub(self.generation?)
    }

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
        if output == 0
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
            (output >= MIN_OUTPUT
                && ms > 0
                && ms <= MAX_ELAPSED_MS
                && output.saturating_mul(1000) <= MAX_TPS * u64::from(ms))
            .then_some(ms)
        };
        let request = request_start.and_then(duration);
        let generation = generation_start
            .filter(|start| request_start.map_or(true, |r| *start >= r))
            .and_then(duration);
        // Heatmap counts actual output even when there is no valid clock.
        // Such samples have no rate and cannot enter either speed breakdown.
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
    pub days: Vec<Day>,
}

#[derive(Debug, Serialize)]
pub struct Day {
    pub date: String,
    pub agent_id: AgentId,
    pub model: String,
    pub requests: usize,
    pub output: u64,
    // Only eligible *timed* requests contribute to the trend. The heatmap
    // also includes short and untimed responses, so its output cannot be used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation: Option<TimeBand>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<TimeBand>,
}

#[derive(Debug, Serialize, Default)]
pub struct TimeBand {
    pub count: usize,
    pub output: u64,
    pub duration_ms: u64,
}

impl TimeBand {
    fn add(&mut self, output: u64, ms: u32) {
        self.count += 1;
        self.output += output;
        self.duration_ms += u64::from(ms);
    }
}

#[derive(Debug, Serialize, Default)]
pub struct SpeedBreakdown {
    pub all: Option<SpeedStats>,
    /// Computed from original samples, not averages of model averages/percentiles.
    pub by_agent: HashMap<AgentId, SpeedStats>,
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
    pub p10: f64,
    pub p90: f64,
    pub first_ms: Option<f64>,
    pub paired: usize,
    pub bands: [TimeBand; 4],
    pub recent: Vec<SpeedPoint>,
}

#[derive(Debug, Serialize)]
pub struct SpeedPoint {
    pub at_ms: i64,
    pub agent_id: AgentId,
    pub model: String,
    pub output_tokens: u64,
    pub duration_ms: u32,
    pub first_ms: Option<u32>,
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
    let mut waits = Vec::new();
    let mut bands: [TimeBand; 4] = Default::default();
    for Timed(sample, ms) in &rows {
        if let Some(wait) = sample.first_ms() {
            waits.push(wait);
        }
        if let Some(date) = DateTime::<Utc>::from_timestamp_millis(sample.at) {
            let band = &mut bands[(date.with_timezone(&Local).hour() / 6) as usize];
            band.add(sample.output, *ms);
        }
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
            first_ms: s.first_ms(),
        })
        .collect();
    rows.sort_unstable_by(|a, b| a.rate().total_cmp(&b.rate()));
    let median = (rows[(count - 1) / 2].rate() + rows[count / 2].rate()) / 2.0;
    waits.sort_unstable();
    let paired = waits.len();
    let first_ms = (paired > 0)
        .then(|| (f64::from(waits[(paired - 1) / 2]) + f64::from(waits[paired / 2])) / 2.);
    Some(SpeedStats {
        paired,
        first_ms,
        bands,
        p10: rows[count.div_ceil(10) - 1].rate(),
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
    let mut by_agent: HashMap<AgentId, Vec<Timed<'_>>> = HashMap::new();
    let mut all = Vec::new();
    for sample in rows {
        if let Some(ms) = duration(sample) {
            let row = Timed(sample, ms);
            all.push(row);
            by_agent.entry(sample.agent.clone()).or_default().push(row);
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
        by_agent: by_agent
            .into_iter()
            .filter_map(|(id, samples)| Some((id, summarize(samples)?)))
            .collect(),
        models,
    }
}

fn report<'a>(
    samples: impl Iterator<Item = &'a Sample>,
    since: i64,
    now: i64,
    skipped_files: usize,
    calendar_only: bool,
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
    // Date boundaries are local. Do not expose file paths or request IDs to the UI.
    let mut days = HashMap::new();
    for sample in &rows {
        let Some(ts) = DateTime::<Utc>::from_timestamp_millis(sample.at) else {
            continue;
        };
        let date = ts.with_timezone(&Local).date_naive();
        let day = days
            .entry((date, &sample.agent, &sample.model))
            .or_insert_with(|| Day {
                date: date.to_string(),
                agent_id: sample.agent.clone(),
                model: sample.model.clone(),
                requests: 0,
                output: 0,
                generation: None,
                request: None,
            });
        if !calendar_only {
            if let Some(ms) = sample.generation {
                day.generation
                    .get_or_insert_with(TimeBand::default)
                    .add(sample.output, ms);
            }
            if let Some(ms) = sample.request {
                day.request
                    .get_or_insert_with(TimeBand::default)
                    .add(sample.output, ms);
            }
        }
        day.requests += 1;
        day.output += sample.output;
    }
    let mut days: Vec<_> = days.into_values().collect();
    days.sort_by(|a, b| {
        (&a.date, a.agent_id.as_str(), &a.model).cmp(&(&b.date, b.agent_id.as_str(), &b.model))
    });
    // The calendar only renders daily totals. Avoid sorting 26 weeks of
    // timings and shipping unused per-model/agent tails over IPC.
    let (generation, request) = if calendar_only {
        Default::default()
    } else {
        (
            breakdown(&rows, |r| r.generation),
            breakdown(&rows, |r| r.request),
        )
    };
    SpeedReport {
        days,
        generation,
        request,
        updated_at_ms: now,
        skipped_files,
    }
}

#[cfg(test)]
mod tests;
