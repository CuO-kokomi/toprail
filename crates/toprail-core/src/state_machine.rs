use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::agent::{AgentErrorCode, AgentId, AgentSession, SessionState};
use crate::approval::{ApprovalRequest, QuestionRequest};

/// One-shot transition events emitted by [`FleetAggregator`] for peek animations,
/// desktop notifications, and sound cues.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HudEvent {
    SessionCompleted {
        agent_id: AgentId,
        session_id: String,
        elapsed_secs: u64,
    },
    ApprovalRequested {
        agent_id: AgentId,
        session_id: Option<String>,
        request_id: String,
        tool_name: String,
    },
    QuestionRequested {
        agent_id: AgentId,
        session_id: Option<String>,
        request_id: String,
    },
    SessionFailed {
        agent_id: AgentId,
        session_id: String,
        code: AgentErrorCode,
    },
    QuotaThresholdReached {
        agent_id: AgentId,
        window_id: String,
        used_percent: f64,
    },
}

/// Complete live fleet snapshot pushed to the HUD frontend.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct SessionFleetState {
    pub dominant_session_id: Option<String>,
    pub dominant_agent_id: Option<AgentId>,
    pub dominant_state: Option<SessionState>,
    pub sessions: Vec<AgentSession>,
    pub pending_approvals: Vec<ApprovalRequest>,
    pub pending_questions: Vec<QuestionRequest>,
    pub active_cwd: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}

/// Stateful cross-agent fleet aggregator that ranks sessions by attention priority
/// and detects meaningful state transitions.
#[derive(Debug, Default)]
pub struct FleetAggregator {
    sessions: HashMap<String, AgentSession>,
    prev_states: HashMap<String, SessionState>,
    task_started_at: HashMap<String, DateTime<Utc>>,
}

impl FleetAggregator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn upsert_session(&mut self, session: AgentSession) -> Vec<HudEvent> {
        let mut events = Vec::new();
        let now = Utc::now();
        let key = format!("{}:{}", session.agent_id, session.id);

        if let Some(prev) = self.prev_states.get(&key) {
            if session.state.is_active() && !prev.is_active() {
                self.task_started_at.insert(key.clone(), now);
            }
            match (&session.state, prev) {
                (SessionState::WaitingUser | SessionState::Completed, p) if p.is_active() => {
                    let elapsed_secs = self
                        .task_started_at
                        .get(&key)
                        .map(|t| (now - *t).num_seconds().max(0) as u64)
                        .unwrap_or(0);
                    events.push(HudEvent::SessionCompleted {
                        agent_id: session.agent_id.clone(),
                        session_id: session.id.clone(),
                        elapsed_secs,
                    });
                }
                (SessionState::Error { code }, p) if !matches!(p, SessionState::Error { .. }) => {
                    events.push(HudEvent::SessionFailed {
                        agent_id: session.agent_id.clone(),
                        session_id: session.id.clone(),
                        code: *code,
                    });
                }
                _ => {}
            }
        } else if session.state.is_active() {
            self.task_started_at.insert(key.clone(), now);
        }

        self.prev_states.insert(key.clone(), session.state.clone());
        self.sessions.insert(key, session);
        events
    }

    pub fn remove_session(&mut self, agent_id: &AgentId, session_id: &str) {
        let key = format!("{agent_id}:{session_id}");
        self.sessions.remove(&key);
        self.prev_states.remove(&key);
        self.task_started_at.remove(&key);
    }

    pub fn snapshot(
        &self,
        pending_approvals: Vec<ApprovalRequest>,
        pending_questions: Vec<QuestionRequest>,
    ) -> SessionFleetState {
        let mut sorted: Vec<AgentSession> = self.sessions.values().cloned().collect();
        sorted.sort_by(|a, b| {
            b.state
                .attention_priority()
                .cmp(&a.state.attention_priority())
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });

        let dominant = sorted.first();
        let active_cwd = sorted.iter().find_map(|s| s.cwd.clone());

        SessionFleetState {
            dominant_session_id: dominant.map(|s| s.id.clone()),
            dominant_agent_id: dominant.map(|s| s.agent_id.clone()),
            dominant_state: dominant.map(|s| s.state.clone()),
            sessions: sorted,
            pending_approvals,
            pending_questions,
            active_cwd,
            updated_at: Some(Utc::now()),
        }
    }
}
