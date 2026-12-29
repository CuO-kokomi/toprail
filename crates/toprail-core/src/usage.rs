use std::collections::HashMap;
use std::ops::AddAssign;

use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};

use crate::agent::AgentId;

/// Shared boundary for today's costs, the agent snapshots and timed requests.
/// Prefer the first midnight when a time zone repeats the hour. If a DST
/// transition skips midnight, start at the first valid minute of the date.
pub fn local_day_start(now: DateTime<Utc>) -> DateTime<Utc> {
    let day = now.with_timezone(&Local).date_naive();
    (0..1440)
        .find_map(|minute| {
            day.and_hms_opt(minute / 60, minute % 60, 0)?
                .and_local_timezone(Local)
                .earliest()
        })
        .map(|start| start.to_utc())
        .unwrap_or(now)
}

/// Identifies the shape/period of a rate-limit quota window (localized by frontend).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum QuotaWindowKind {
    RollingHours { hours: u32 },
    RollingDays { days: u32 },
    Daily,
    Monthly,
    ModelPool { pool_key: String },
    Custom { duration_secs: u64 },
}

/// Normalized quota utilization window (5h/7d, daily, or multi-pool).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct QuotaWindow {
    pub id: String,
    pub kind: QuotaWindowKind,
    /// Percentage used in `0.0..=100.0`.
    pub used_percent: f64,
    pub resets_at: Option<DateTime<Utc>>,
}

impl QuotaWindow {
    /// Grace window after `resets_at` before a past-reset reading is treated as expired/stale.
    pub const EXPIRED_GRACE_SECS: i64 = 60;

    /// Returns whether a quota window captured at `snapshot_ts` is still fresh at `now`.
    /// - Windows whose `resets_at` passed more than 60s ago belong to an expired period and
    ///   must be discarded rather than fabricated into a fake `100% / resetting soon` ring.
    /// - Windows without `resets_at` (e.g. an untouched 5h bucket) stay fresh only within
    ///   their nominal rolling duration from `snapshot_ts`.
    pub fn is_fresh_at(&self, snapshot_ts: DateTime<Utc>, now: DateTime<Utc>) -> bool {
        if let Some(resets_at) = self.resets_at {
            return resets_at > now - chrono::Duration::seconds(Self::EXPIRED_GRACE_SECS);
        }
        let max_age = match &self.kind {
            QuotaWindowKind::RollingHours { hours } => chrono::Duration::hours(i64::from(*hours)),
            QuotaWindowKind::RollingDays { days } => chrono::Duration::days(i64::from(*days)),
            QuotaWindowKind::Daily => chrono::Duration::hours(24),
            QuotaWindowKind::Monthly => chrono::Duration::days(30),
            QuotaWindowKind::ModelPool { pool_key } => {
                if pool_key.to_ascii_lowercase().ends_with("5h") {
                    chrono::Duration::hours(5)
                } else {
                    chrono::Duration::days(7)
                }
            }
            QuotaWindowKind::Custom { duration_secs } => {
                chrono::Duration::seconds((*duration_secs).min(i64::MAX as u64) as i64)
            }
        };
        now - snapshot_ts <= max_age
    }

    /// Returns effective used percentage, resetting to `0.0` once `resets_at` has elapsed.
    pub fn effective_used_percent(&self, now: DateTime<Utc>) -> f64 {
        if let Some(resets_at) = self.resets_at {
            if resets_at <= now {
                return 0.0;
            }
        }
        self.used_percent.clamp(0.0, 100.0)
    }

    pub fn remaining_percent(&self, now: DateTime<Utc>) -> f64 {
        (100.0 - self.effective_used_percent(now)).clamp(0.0, 100.0)
    }
}

/// Clearly distinguishes API-equivalent estimated USD from subscription quota percentages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CostBasis {
    ApiEquivalent,
    ReportedByAgent,
    SubscriptionQuota,
}

/// Safe, zero-scraping provenance tag for usage/quota telemetry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TelemetrySource {
    Statusline,
    LocalLogs,
    LocalSqlite,
    OfficialCli,
    ApiKeyOptIn,
}

/// Granular token counters supporting prompt caching and reasoning models.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TokenTotals {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub reasoning_tokens: u64,
}

impl TokenTotals {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cache_read_tokens)
            .saturating_add(self.cache_write_tokens)
            .saturating_add(self.reasoning_tokens)
    }
}

impl AddAssign for TokenTotals {
    fn add_assign(&mut self, rhs: Self) {
        self.input_tokens = self.input_tokens.saturating_add(rhs.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(rhs.output_tokens);
        self.cache_read_tokens = self.cache_read_tokens.saturating_add(rhs.cache_read_tokens);
        self.cache_write_tokens = self
            .cache_write_tokens
            .saturating_add(rhs.cache_write_tokens);
        self.reasoning_tokens = self.reasoning_tokens.saturating_add(rhs.reasoning_tokens);
    }
}

/// Per-agent usage & quota snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct AgentUsageSnapshot {
    pub agent_id: AgentId,
    pub windows: Vec<QuotaWindow>,
    pub tokens_today: TokenTotals,
    pub cost_today_usd: Option<f64>,
    pub cost_basis: CostBasis,
    pub plan_tier: Option<String>,
    pub active_model: Option<String>,
    pub source: TelemetrySource,
    pub updated_at: DateTime<Utc>,
}

impl AgentUsageSnapshot {
    /// Drops stale/expired quota windows relative to `now` and downgrades `cost_basis`
    /// from `SubscriptionQuota` when no fresh quota windows remain.
    ///
    /// If the snapshot carries timestamped quota windows and every single one of them has
    /// already passed its reset deadline (`resets_at <= now - 60s`), any sibling untouched
    /// buckets without `resets_at` (e.g. `3p-5h` with `reset_in_seconds: 0`) are also cleared
    /// so stale statusline snapshots never masquerade as fresh `100%` quota rings.
    pub fn prune_stale_windows(&mut self, now: DateTime<Utc>) {
        let snap_ts = self.updated_at;
        let has_any_timestamped = self.windows.iter().any(|w| w.resets_at.is_some());
        let has_fresh_timestamped = self
            .windows
            .iter()
            .any(|w| w.resets_at.is_some() && w.is_fresh_at(snap_ts, now));
        if has_any_timestamped && !has_fresh_timestamped {
            self.windows.clear();
        } else {
            self.windows.retain(|w| w.is_fresh_at(snap_ts, now));
        }
        if self.windows.is_empty() && self.cost_basis == CostBasis::SubscriptionQuota {
            self.cost_basis = CostBasis::ApiEquivalent;
        }
    }
}

/// Aggregated token & USD spend per agent within a time window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct AgentCostBreakdown {
    pub agent_id: AgentId,
    pub tokens: TokenTotals,
    pub cost_usd: f64,
    /// At least one non-empty record has neither a reported cost nor a known price.
    #[serde(default)]
    pub unpriced: bool,
    pub session_count: u32,
}

/// Aggregated token & USD spend per model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ModelBreakdown {
    pub model: String,
    pub agent_id: AgentId,
    pub tokens: TokenTotals,
    pub cost_usd: f64,
    /// At least one non-empty record has neither a reported cost nor a known price.
    #[serde(default)]
    pub unpriced: bool,
    pub session_count: u32,
}

/// Canonical alias for per-model entries inside [`CostWindowBreakdown`].
pub type ModelCostBreakdown = ModelBreakdown;

/// Compact spend history. Keys in the parent map are local dates for rolling
/// periods, or six-hour band indices (0–3) for today, matching speed bands.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SpendBucket {
    pub tokens: u64,
    pub cost_usd: f64,
    pub unpriced: bool,
}

/// Time-windowed cost & token breakdown (`today`, `last_7d`, or `last_30d`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub struct CostWindowBreakdown {
    pub total_usd: f64,
    pub tokens: TokenTotals,
    pub by_agent: Vec<AgentCostBreakdown>,
    pub by_model: Vec<ModelCostBreakdown>,
    /// Project totals for this window, scoped before merging identical paths across agents.
    #[serde(default)]
    pub projects_by_agent: HashMap<AgentId, Vec<ProjectBreakdown>>,
    #[serde(default)]
    pub by_time: HashMap<AgentId, HashMap<String, SpendBucket>>,
}

/// Aggregated token & USD spend per repository/project directory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ProjectBreakdown {
    pub project_name: String,
    pub cwd: String,
    pub tokens: TokenTotals,
    pub cost_usd: f64,
    /// At least one non-empty record has neither a reported cost nor a known price.
    #[serde(default)]
    pub unpriced: bool,
    pub session_count: u32,
}

/// Unified fleet-wide cost & burn-rate dashboard payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct CostSummary {
    pub today_usd: f64,
    pub last_7d_usd: f64,
    pub last_30d_usd: f64,
    pub hourly_burn_rate_usd: f64,
    pub today_tokens: TokenTotals,
    pub last_7d_tokens: TokenTotals,
    pub by_model: Vec<ModelBreakdown>,
    pub by_project: Vec<ProjectBreakdown>,
    pub by_agent: HashMap<AgentId, AgentUsageSnapshot>,
    #[serde(default)]
    pub today_breakdown: CostWindowBreakdown,
    #[serde(default)]
    pub last_7d_breakdown: CostWindowBreakdown,
    #[serde(default)]
    pub last_30d_breakdown: CostWindowBreakdown,
    pub pricing_updated_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
}

impl Default for CostSummary {
    fn default() -> Self {
        Self {
            today_usd: 0.0,
            last_7d_usd: 0.0,
            last_30d_usd: 0.0,
            hourly_burn_rate_usd: 0.0,
            today_tokens: TokenTotals::default(),
            last_7d_tokens: TokenTotals::default(),
            by_model: Vec::new(),
            by_project: Vec::new(),
            by_agent: HashMap::new(),
            today_breakdown: CostWindowBreakdown::default(),
            last_7d_breakdown: CostWindowBreakdown::default(),
            last_30d_breakdown: CostWindowBreakdown::default(),
            pricing_updated_at: None,
            updated_at: Utc::now(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn prune_stale_windows_drops_past_reset_and_sibling_untouched_buckets() {
        let now = Utc::now();
        let mut snap = AgentUsageSnapshot {
            agent_id: AgentId::Antigravity,
            windows: vec![
                QuotaWindow {
                    id: "gemini_5h".into(),
                    kind: QuotaWindowKind::ModelPool {
                        pool_key: "gemini_5h".into(),
                    },
                    used_percent: 72.0,
                    resets_at: Some(now - Duration::days(6)),
                },
                QuotaWindow {
                    id: "gemini_7d".into(),
                    kind: QuotaWindowKind::ModelPool {
                        pool_key: "gemini_7d".into(),
                    },
                    used_percent: 22.0,
                    resets_at: Some(now - Duration::hours(2)),
                },
                QuotaWindow {
                    id: "claude_5h".into(),
                    kind: QuotaWindowKind::ModelPool {
                        pool_key: "claude_5h".into(),
                    },
                    used_percent: 0.0,
                    resets_at: None,
                },
            ],
            tokens_today: TokenTotals::default(),
            cost_today_usd: None,
            cost_basis: CostBasis::SubscriptionQuota,
            plan_tier: Some("Google AI Pro".into()),
            active_model: None,
            source: TelemetrySource::Statusline,
            updated_at: now - Duration::days(6),
        };

        snap.prune_stale_windows(now);
        assert!(snap.windows.is_empty());
        assert_eq!(snap.cost_basis, CostBasis::ApiEquivalent);
    }

    #[test]
    fn prune_stale_windows_keeps_active_future_windows_and_fresh_sibling() {
        let now = Utc::now();
        let mut snap = AgentUsageSnapshot {
            agent_id: AgentId::Antigravity,
            windows: vec![
                QuotaWindow {
                    id: "gemini_5h".into(),
                    kind: QuotaWindowKind::ModelPool {
                        pool_key: "gemini_5h".into(),
                    },
                    used_percent: 45.0,
                    resets_at: Some(now + Duration::hours(3)),
                },
                QuotaWindow {
                    id: "claude_5h".into(),
                    kind: QuotaWindowKind::ModelPool {
                        pool_key: "claude_5h".into(),
                    },
                    used_percent: 0.0,
                    resets_at: None,
                },
            ],
            tokens_today: TokenTotals::default(),
            cost_today_usd: None,
            cost_basis: CostBasis::SubscriptionQuota,
            plan_tier: Some("Google AI Pro".into()),
            active_model: None,
            source: TelemetrySource::Statusline,
            updated_at: now - Duration::minutes(10),
        };

        snap.prune_stale_windows(now);
        assert_eq!(snap.windows.len(), 2);
        assert_eq!(snap.cost_basis, CostBasis::SubscriptionQuota);
    }
}
