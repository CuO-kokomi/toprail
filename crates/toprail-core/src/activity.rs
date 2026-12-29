//! Durable local review queue. No transcript, tool arguments or generated summaries.
use crate::{AgentUsageSnapshot, CostBasis, FleetAggregator, HudEvent};
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::Path;

// Counts are from observed starts, not a claim that edits succeeded or
// that a particular working-tree change belongs to this agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSummary {
    pub reads: u32,
    pub edits: u32,
    pub commands: u32,
    pub other: u32,
}

impl ToolSummary {
    pub fn observe(&mut self, category: crate::agent::ToolCategory) {
        use crate::agent::ToolCategory::*;
        let n = match category {
            FileRead | Search => &mut self.reads,
            FileEdit | FileWrite => &mut self.edits,
            Shell => &mut self.commands,
            _ => &mut self.other,
        };
        *n = n.saturating_add(1);
    }

    pub fn total(&self) -> u32 {
        self.reads
            .saturating_add(self.edits)
            .saturating_add(self.commands)
            .saturating_add(self.other)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Receipt {
    pub agent_id: String,
    pub session_id: String,
    pub project: Option<String>,
    pub model: Option<String>,
    pub branch: Option<String>,
    pub finished_at: DateTime<Utc>,
    pub elapsed_secs: Option<u64>,
    pub last_output: Option<u64>,
    pub tools: u32,
    #[serde(default)]
    pub breakdown: ToolSummary,
    pub error: Option<crate::AgentErrorCode>,
}

impl Receipt {
    pub fn capture(fleet: &FleetAggregator, event: &HudEvent) -> Option<Self> {
        let (agent, id, elapsed_secs, error) = match event {
            HudEvent::SessionCompleted {
                agent_id,
                session_id,
                elapsed_secs,
            } => (agent_id, session_id, Some(*elapsed_secs), None),
            HudEvent::SessionFailed {
                agent_id,
                session_id,
                code,
            } => (agent_id, session_id, None, Some(*code)),
            _ => return None,
        };
        let s = fleet.get_session(agent, id)?;
        let breakdown = fleet.observed_tools(agent, id);
        Some(Self {
            agent_id: agent.as_str().into(),
            session_id: id.clone(),
            project: s.project_name.clone(),
            branch: s.git_branch.clone(),
            model: s.model.clone(),
            finished_at: s.updated_at,
            elapsed_secs,
            // A snapshot may contain only the most recent response. Never call
            // this a total for a multi-step task.
            last_output: s.turn_tokens.map(|t| t.output_tokens).filter(|n| *n > 0),
            tools: breakdown.total(),
            breakdown,
            error,
        })
    }
}

#[derive(Debug, Serialize)]
pub struct Review {
    pub id: i64,
    pub handled: bool,
    #[serde(flatten)]
    pub receipt: Receipt,
}

#[derive(Debug, Serialize)]
pub struct QuotaPoint {
    pub at: i64,
    pub used: f64,
    pub reset: Option<i64>,
}

pub struct Journal(Connection);

impl Journal {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS reviews(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                agent TEXT NOT NULL, session TEXT NOT NULL, ts TEXT NOT NULL,
                failed INTEGER NOT NULL, body TEXT NOT NULL, handled INTEGER,
                UNIQUE(agent,session,ts,failed));
             CREATE TABLE IF NOT EXISTS observations(
                agent TEXT NOT NULL, window TEXT NOT NULL, bucket INTEGER NOT NULL,
                ts INTEGER NOT NULL, used REAL NOT NULL, reset INTEGER,
                PRIMARY KEY(agent,window,bucket));",
        )?;
        db.execute(
            "DELETE FROM reviews WHERE handled < ?1",
            [(Utc::now() - Duration::days(30)).timestamp_millis()],
        )?;
        db.execute(
            "DELETE FROM observations WHERE ts < ?1",
            [(Utc::now() - Duration::days(7)).timestamp_millis()],
        )?;
        Ok(Self(db))
    }

    pub fn persistent(&self) -> bool {
        self.0.path().is_some_and(|p| !p.is_empty())
    }

    pub fn add(&self, r: &Receipt) -> rusqlite::Result<bool> {
        let json = serde_json::to_string(r)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        Ok(self.0.execute(
            "INSERT OR IGNORE INTO reviews(agent,session,ts,failed,body) VALUES(?,?,?,?,?)",
            params![
                r.agent_id,
                r.session_id,
                r.finished_at.to_rfc3339(),
                r.error.is_some(),
                json
            ],
        )? == 1)
    }

    pub fn set_handled(&self, id: i64, handled: bool) -> rusqlite::Result<bool> {
        let at = handled.then(|| Utc::now().timestamp_millis());
        Ok(self
            .0
            .execute("UPDATE reviews SET handled=?1 WHERE id=?2", params![at, id])?
            == 1)
    }

    pub fn reviews(&self) -> rusqlite::Result<Vec<Review>> {
        let mut stmt = self.0.prepare(
            "SELECT id,handled IS NOT NULL,body FROM reviews
             WHERE handled IS NULL OR id IN (SELECT id FROM reviews WHERE handled >= ?1 ORDER BY handled DESC LIMIT 100)
             ORDER BY id DESC"
        )?;
        let cutoff = (Utc::now() - Duration::days(30)).timestamp_millis();
        let rows = stmt.query_map([cutoff], |row| {
            let body: String = row.get(2)?;
            let receipt = serde_json::from_str(&body).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    2,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?;
            Ok(Review {
                id: row.get(0)?,
                handled: row.get(1)?,
                receipt,
            })
        })?;
        rows.collect()
    }

    // Use original provider timestamps, not the time of a merged cost refresh.
    pub fn observe(&self, usage: &AgentUsageSnapshot, now: DateTime<Utc>) -> rusqlite::Result<()> {
        let at = usage.updated_at;
        if usage.cost_basis != CostBasis::SubscriptionQuota
            || at > now + Duration::minutes(1)
            || at < now - Duration::days(7)
            || usage.windows.is_empty()
        {
            return Ok(());
        }
        let mut stmt = self.0.prepare_cached(
            "INSERT INTO observations(agent,window,bucket,ts,used,reset) VALUES(?,?,?,?,?,?)
             ON CONFLICT(agent,window,bucket) DO UPDATE SET ts=excluded.ts, used=excluded.used, reset=excluded.reset
             WHERE excluded.ts>ts OR (excluded.ts=ts AND (excluded.used<>used OR excluded.reset IS NOT reset))"
        )?;
        for w in &usage.windows {
            if !(0.0..=100.0).contains(&w.used_percent) || !w.is_fresh_at(at, now) {
                continue;
            }
            stmt.execute(params![
                usage.agent_id.as_str(),
                w.id,
                at.timestamp() / 60,
                at.timestamp_millis(),
                w.used_percent,
                w.resets_at.map(|v| v.timestamp_millis())
            ])?;
        }
        Ok(())
    }

    pub fn quota(&self, agent: &str, window: &str) -> rusqlite::Result<Vec<QuotaPoint>> {
        let mut stmt = self.0.prepare(
            "SELECT ts,used,reset FROM observations WHERE agent=? AND window=? AND bucket>=? ORDER BY bucket"
        )?;
        let rows = stmt.query_map(
            params![
                agent,
                window,
                (Utc::now() - Duration::days(7)).timestamp() / 60
            ],
            |r| {
                Ok(QuotaPoint {
                    at: r.get(0)?,
                    used: r.get(1)?,
                    reset: r.get(2)?,
                })
            },
        )?;
        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AgentId, QuotaWindow, QuotaWindowKind, TelemetrySource};
    #[test]
    fn simultaneous_reviews_survive_restart_and_are_acknowledged_independently() {
        let path = std::env::temp_dir().join(format!("toprail-{}.db", uuid::Uuid::new_v4()));
        let mut r = Receipt {
            agent_id: "codex".into(),
            session_id: "one".into(),
            project: None,
            model: None,
            branch: None,
            finished_at: Utc::now(),
            elapsed_secs: Some(4),
            last_output: Some(841),
            tools: 6,
            breakdown: ToolSummary {
                reads: 6,
                ..ToolSummary::default()
            },
            error: None,
        };
        {
            let j = Journal::open(&path).unwrap();
            assert!(j.persistent());
            assert!(j.add(&r).unwrap());
            assert!(!j.add(&r).unwrap());
            r.agent_id = "claude_code".into();
            assert!(j.add(&r).unwrap());
            let pending = j.reviews().unwrap();
            assert_eq!(pending.len(), 2);
            assert!(j.set_handled(pending[0].id, true).unwrap());
            assert!(!j.add(&r).unwrap());
            r.finished_at += Duration::seconds(20);
            assert!(j.add(&r).unwrap());
        }
        {
            let j = Journal::open(&path).unwrap();
            let rows = j.reviews().unwrap();
            assert_eq!(rows.iter().filter(|r| !r.handled).count(), 2);
            assert_eq!(rows[1].receipt.agent_id, "claude_code");
            assert!(j.set_handled(rows[1].id, false).unwrap());
            assert!(j.reviews().unwrap().iter().all(|r| !r.handled));
            assert!(!j.set_handled(777, true).unwrap());
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn quota_samples_are_bucketed_per_agent_and_out_of_order_updates_cannot_rewind() {
        let j = Journal::open(Path::new(":memory:")).unwrap();
        let now = Utc::now();
        assert!(!j.persistent());
        let mut snapshot = AgentUsageSnapshot {
            agent_id: AgentId::Codex,
            windows: vec![QuotaWindow {
                id: "short".into(),
                kind: QuotaWindowKind::RollingHours { hours: 5 },
                used_percent: 14.,
                resets_at: Some(now + Duration::hours(3)),
            }],
            tokens_today: Default::default(),
            cost_today_usd: None,
            cost_basis: CostBasis::SubscriptionQuota,
            plan_tier: None,
            active_model: None,
            source: TelemetrySource::LocalLogs,
            updated_at: now,
        };
        for (mins, used) in [(1, 5.), (0, 12.), (0, 14.), (1, 6.)] {
            snapshot.updated_at = now - Duration::minutes(mins);
            snapshot.windows[0].used_percent = used;
            j.observe(&snapshot, now).unwrap();
        }
        let points = j.quota("codex", "short").unwrap();
        assert_eq!(points.len(), 2);
        assert_eq!(points[1].used, 14.);
        assert!(j.quota("claude_code", "short").unwrap().is_empty());
    }
}
