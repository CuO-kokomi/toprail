use std::collections::HashMap;
use std::ops::AddAssign;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::agent::AgentId;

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

/// Aggregated token & USD spend per model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ModelBreakdown {
    pub model: String,
    pub agent_id: AgentId,
    pub tokens: TokenTotals,
    pub cost_usd: f64,
    pub session_count: u32,
}

/// Aggregated token & USD spend per repository/project directory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ProjectBreakdown {
    pub project_name: String,
    pub cwd: String,
    pub tokens: TokenTotals,
    pub cost_usd: f64,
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
            pricing_updated_at: None,
            updated_at: Utc::now(),
        }
    }
}
