use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::agent::{
    AgentErrorCode, AgentId, AgentSession, NormalizedAgentEvent, PromptCacheWindow, SessionState,
};
use crate::approval::{ApprovalRequest, QuestionRequest};
use crate::usage::AgentUsageSnapshot;

/// Default quota warning thresholds (percent used) for [`HudEvent::QuotaThresholdReached`].
pub const DEFAULT_QUOTA_THRESHOLDS: [f64; 3] = [80.0, 90.0, 95.0];

/// Default maximum session inactivity window (30 minutes) before stale pruning.
pub const DEFAULT_STALE_SESSION_SECS: i64 = 30 * 60;

/// Maximum inactivity window (3 minutes) before an unattached (`pid.is_none()`)
/// [`SessionState::Error`] session is pruned as stale.
pub const DEFAULT_STALE_ERROR_SESSION_SECS: i64 = crate::agent::FRESH_ERROR_PRIORITY_SECS;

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

/// Returns `true` when `session` is currently compacting / compressing its context window.
///
/// Adapters represent compaction without mutating the wire `SessionState` enum by marking
/// an active session with an active tool named `"compact"` or `"compacting"`.
pub fn is_session_compacting(session: &AgentSession) -> bool {
    if !session.state.is_active() {
        return false;
    }
    session.active_tool.as_ref().is_some_and(|t| {
        let name = t.name.to_ascii_lowercase();
        name == "compact" || name == "compacting" || name == "pre_compress"
    })
}

/// Computes deterministic age-aware attention priority across all 8 coding agents at `now`:
/// `WaitingApproval (100) > WaitingAnswer (95) > Fresh Error (90, <= 3m) > RunningTool (70)
///  > Compacting (68) > Thinking (65) > WaitingUser (50) > Completed (40)
///  > Idle (20) > Stale Error (15, > 3m) > Disconnected (0)`.
pub fn effective_priority_at(session: &AgentSession, now: DateTime<Utc>) -> u8 {
    if is_session_compacting(session) {
        return 68;
    }
    let age_secs = (now - session.updated_at).num_seconds();
    session.state.attention_priority_with_age(age_secs)
}

/// Computes deterministic age-aware attention priority relative to `Utc::now()`.
pub fn effective_priority(session: &AgentSession) -> u8 {
    effective_priority_at(session, Utc::now())
}

/// Checks whether a process with the given OS PID is currently alive.
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        let Ok(pid_i32) = i32::try_from(pid) else {
            return false;
        };
        // SAFETY: POSIX `kill(pid, 0)` performs existence/permission check without sending a signal.
        let rc = unsafe { kill(pid_i32, 0) };
        if rc == 0 {
            return true;
        }
        // EPERM (1 on macOS/Linux) means the process exists under another user/sandbox.
        matches!(std::io::Error::last_os_error().raw_os_error(), Some(1))
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{
            CloseHandle, GetLastError, ERROR_ACCESS_DENIED, STILL_ACTIVE,
        };
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };

        // SAFETY: Opens a handle strictly for process exit-code query and closes it immediately.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            // ERROR_ACCESS_DENIED means the process exists under an elevated/protected token.
            return unsafe { GetLastError() == ERROR_ACCESS_DENIED };
        }
        let mut exit_code: u32 = 0;
        let ok = unsafe { GetExitCodeProcess(handle, &mut exit_code) != 0 };
        unsafe {
            CloseHandle(handle);
        }
        ok && exit_code == (STILL_ACTIVE as u32)
    }
    #[cfg(not(any(unix, target_os = "windows")))]
    {
        true
    }
}

/// Stateful cross-agent fleet aggregator that ranks sessions by deterministic attention priority,
/// emits one-shot [`HudEvent`] transitions, tracks 5-minute prompt-cache warmth windows,
/// prunes stale/dead-PID sessions, and reconciles approvals handled elsewhere.
#[derive(Debug, Default)]
pub struct FleetAggregator {
    sessions: HashMap<String, AgentSession>,
    prev_states: HashMap<String, SessionState>,
    tool_count: HashMap<String, crate::activity::ToolSummary>,
    task_started_at: HashMap<String, DateTime<Utc>>,
    ended_sessions: HashMap<String, DateTime<Utc>>,
    fired_quota_alerts: HashSet<String>,
}

impl FleetAggregator {
    pub fn new() -> Self {
        Self::default()
    }

    fn session_key(agent_id: &AgentId, session_id: &str) -> String {
        format!("{agent_id}:{session_id}")
    }

    /// Upserts a live session snapshot using the current UTC clock.
    pub fn upsert_session(&mut self, session: AgentSession) -> Vec<HudEvent> {
        self.upsert_session_at(session, Utc::now())
    }

    /// Upserts a live session snapshot with an explicit timestamp (ideal for deterministic tests).
    pub fn upsert_session_at(
        &mut self,
        mut session: AgentSession,
        now: DateTime<Utc>,
    ) -> Vec<HudEvent> {
        let mut events = Vec::new();
        let key = Self::session_key(&session.agent_id, &session.id);

        // Ignore stale passive polls (`pid.is_none()`) that try to resurrect an ended/pruned
        // session with an older timestamp or overwrite a fresher live snapshot.
        if session.pid.is_none() {
            if let Some(ended_at) = self.ended_sessions.get(&key) {
                if session.updated_at <= *ended_at {
                    return events;
                }
            }
            if let Some(existing) = self.sessions.get(&key) {
                if session.updated_at < existing.updated_at {
                    return events;
                }
            }
        }

        self.ended_sessions.remove(&key);

        // Waiting for a decision pauses a turn; it does not start a new task.
        let in_turn = |s: &SessionState| {
            s.is_active()
                || matches!(
                    s,
                    SessionState::WaitingApproval | SessionState::WaitingAnswer
                )
        };
        let new_turn = in_turn(&session.state) && !self.prev_states.get(&key).is_some_and(in_turn);
        if new_turn {
            self.task_started_at.insert(key.clone(), now);
            self.tool_count.remove(&key);
        }
        if let Some(tool) = &session.active_tool {
            let previous = self.sessions.get(&key).and_then(|s| s.active_tool.as_ref());
            if session.state.is_active()
                && (new_turn
                    || !previous
                        .is_some_and(|t| t.name == tool.name && t.started_at == tool.started_at))
            {
                self.tool_count
                    .entry(key.clone())
                    .or_default()
                    .observe(tool.category);
            }
        }

        // Preserve previously known metadata when partial hook events omit optional fields.
        if let Some(existing) = self.sessions.get(&key) {
            if session.started_at > existing.started_at {
                session.started_at = existing.started_at;
            }
            if session.cwd.is_none() {
                session.cwd = existing.cwd.clone();
            }
            if session.project_name.is_none() {
                session.project_name = existing.project_name.clone();
            }
            if session.git_branch.is_none() {
                session.git_branch = existing.git_branch.clone();
            }
            if session.model.is_none() {
                session.model = existing.model.clone();
            }
            if session.pid.is_none() {
                session.pid = existing.pid;
            }
            if session.tty.is_none() {
                session.tty = existing.tty.clone();
            }
            if session.transcript_path.is_none() {
                session.transcript_path = existing.transcript_path.clone();
            }
            if session.context.is_none() {
                session.context = existing.context.clone();
            }
            if session.prompt_cache.is_none() {
                session.prompt_cache = existing.prompt_cache.clone();
            }
            if session.subagents.is_empty() && !existing.subagents.is_empty() {
                // Keep live subagents across tool updates unless session becomes idle/completed.
                if session.state.is_active() {
                    session.subagents = existing.subagents.clone();
                }
            }
            if !new_turn && session.turn_tokens.is_none() {
                session.turn_tokens = existing.turn_tokens;
            }
            if session.estimated_cost_usd.is_none() {
                session.estimated_cost_usd = existing.estimated_cost_usd;
            }
            if session.last_summary.is_none()
                && matches!(
                    session.state,
                    SessionState::WaitingUser | SessionState::Completed
                )
            {
                session.last_summary = existing.last_summary.clone();
            }
        }

        // Maintain 5-minute prompt-cache TTL window on active turns or turn completions.
        let cached_tokens = session
            .turn_tokens
            .map(|t| t.cache_read_tokens.saturating_add(t.cache_write_tokens))
            .filter(|&c| c > 0)
            .or_else(|| {
                session
                    .prompt_cache
                    .as_ref()
                    .and_then(|pc| pc.cached_tokens)
            });

        let should_refresh_cache = session.state.is_active()
            || matches!(
                session.state,
                SessionState::WaitingUser | SessionState::Completed
            )
            || session.turn_tokens.is_some();

        if should_refresh_cache && session.prompt_cache.is_none() {
            session.prompt_cache = Some(PromptCacheWindow::from_turn(
                session.updated_at.min(now),
                PromptCacheWindow::DEFAULT_TTL_SECS,
                cached_tokens,
            ));
        } else if matches!(
            session.state,
            SessionState::Thinking | SessionState::WaitingUser | SessionState::Completed
        ) {
            let turn_ts = session.updated_at.min(now);
            let ttl = session
                .prompt_cache
                .as_ref()
                .map(|p| p.ttl_secs)
                .unwrap_or(PromptCacheWindow::DEFAULT_TTL_SECS);
            session.prompt_cache = Some(PromptCacheWindow::from_turn(turn_ts, ttl, cached_tokens));
        }

        // Emit one-shot state transition events.
        if let Some(prev) = self.prev_states.get(&key) {
            match (&session.state, prev) {
                (SessionState::WaitingUser | SessionState::Completed, p) if in_turn(p) => {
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
        }

        self.prev_states.insert(key.clone(), session.state.clone());
        self.sessions.insert(key, session);
        events
    }

    /// Applies any [`NormalizedAgentEvent`] emitted by an adapter.
    pub fn apply_event(&mut self, event: NormalizedAgentEvent) -> Vec<HudEvent> {
        self.apply_event_at(event, Utc::now())
    }

    /// Applies a [`NormalizedAgentEvent`] at an explicit UTC timestamp.
    pub fn apply_event_at(
        &mut self,
        event: NormalizedAgentEvent,
        now: DateTime<Utc>,
    ) -> Vec<HudEvent> {
        match event {
            NormalizedAgentEvent::SessionUpdated { session } => {
                self.upsert_session_at(session, now)
            }
            NormalizedAgentEvent::SessionEnded {
                agent_id,
                session_id,
            } => {
                self.remove_session_at(&agent_id, &session_id, now);
                Vec::new()
            }
            NormalizedAgentEvent::ApprovalRequested { request } => {
                if let Some(sid) = &request.session_id {
                    let key = Self::session_key(&request.agent_id, sid);
                    if let Some(existing) = self.sessions.get_mut(&key) {
                        existing.state = SessionState::WaitingApproval;
                        existing.updated_at = now;
                        self.prev_states.insert(key, SessionState::WaitingApproval);
                    }
                }
                vec![HudEvent::ApprovalRequested {
                    agent_id: request.agent_id,
                    session_id: request.session_id,
                    request_id: request.request_id,
                    tool_name: request.tool_name,
                }]
            }
            NormalizedAgentEvent::QuestionRequested { request } => {
                if let Some(sid) = &request.session_id {
                    let key = Self::session_key(&request.agent_id, sid);
                    if let Some(existing) = self.sessions.get_mut(&key) {
                        existing.state = SessionState::WaitingAnswer;
                        existing.updated_at = now;
                        self.prev_states.insert(key, SessionState::WaitingAnswer);
                    }
                }
                vec![HudEvent::QuestionRequested {
                    agent_id: request.agent_id,
                    session_id: request.session_id,
                    request_id: request.request_id,
                }]
            }
            NormalizedAgentEvent::UsageReported { snapshot } => {
                self.evaluate_quota_thresholds(&snapshot, &DEFAULT_QUOTA_THRESHOLDS, now)
            }
            NormalizedAgentEvent::ContextReported {
                agent_id,
                session_id,
                context,
                cost_usd,
            } => {
                let key = Self::session_key(&agent_id, &session_id);
                if let Some(session) = self.sessions.get_mut(&key) {
                    if let Some(model) = &context.model {
                        session.model = Some(model.clone());
                    }
                    session.context = Some(context);
                    if let Some(usd) = cost_usd {
                        session.estimated_cost_usd = Some(usd);
                    }
                    session.updated_at = now;
                }
                Vec::new()
            }
        }
    }

    /// Evaluates quota utilization windows and emits [`HudEvent::QuotaThresholdReached`]
    /// at most once per `(agent_id, window_id, resets_at, threshold)`.
    pub fn evaluate_quota_thresholds(
        &mut self,
        snapshot: &AgentUsageSnapshot,
        thresholds: &[f64],
        now: DateTime<Utc>,
    ) -> Vec<HudEvent> {
        let mut events = Vec::new();
        for window in &snapshot.windows {
            let effective = window.effective_used_percent(now);
            let reset_key = window
                .resets_at
                .map(|dt| dt.timestamp().to_string())
                .unwrap_or_else(|| "none".to_string());

            for &threshold in thresholds {
                if effective >= threshold {
                    let dedup_key = format!(
                        "{}:{}:{}:{}",
                        snapshot.agent_id, window.id, reset_key, threshold as u32
                    );
                    if self.fired_quota_alerts.insert(dedup_key) {
                        events.push(HudEvent::QuotaThresholdReached {
                            agent_id: snapshot.agent_id.clone(),
                            window_id: window.id.clone(),
                            used_percent: effective,
                        });
                    }
                }
            }
        }
        events
    }

    /// Removes a live session from the fleet.
    pub fn remove_session(&mut self, agent_id: &AgentId, session_id: &str) {
        self.remove_session_at(agent_id, session_id, Utc::now());
    }

    fn remove_session_at(&mut self, agent_id: &AgentId, session_id: &str, now: DateTime<Utc>) {
        let key = Self::session_key(agent_id, session_id);
        self.sessions.remove(&key);
        self.prev_states.remove(&key);
        self.task_started_at.remove(&key);
        self.tool_count.remove(&key);
        self.ended_sessions.insert(key, now);
    }

    /// Explicitly refreshes the 5-minute prompt-cache warmth window for a session.
    pub fn refresh_prompt_cache(
        &mut self,
        agent_id: &AgentId,
        session_id: &str,
        cached_tokens: Option<u64>,
        now: DateTime<Utc>,
    ) -> bool {
        let key = Self::session_key(agent_id, session_id);
        if let Some(session) = self.sessions.get_mut(&key) {
            let ttl = session
                .prompt_cache
                .as_ref()
                .map(|p| p.ttl_secs)
                .unwrap_or(PromptCacheWindow::DEFAULT_TTL_SECS);
            session.prompt_cache = Some(PromptCacheWindow::from_turn(now, ttl, cached_tokens));
            return true;
        }
        false
    }

    /// Returns remaining warm prompt-cache seconds for a session, or `None` if untracked.
    pub fn active_prompt_cache_remaining(
        &self,
        agent_id: &AgentId,
        session_id: &str,
        now: DateTime<Utc>,
    ) -> Option<u64> {
        let key = Self::session_key(agent_id, session_id);
        self.sessions
            .get(&key)
            .and_then(|s| s.prompt_cache.as_ref())
            .map(|pc| pc.remaining_secs(now))
    }

    /// Prunes sessions whose `updated_at` is older than `max_age_secs` relative to `now`.
    ///
    /// Passively tracked (`pid.is_none()`) [`SessionState::Error`] sessions are pruned sooner
    /// (at `min(max_age_secs, DEFAULT_STALE_ERROR_SESSION_SECS)`, i.e. 3 minutes) so dead
    /// errored transcripts without a live process do not linger in the fleet.
    pub fn prune_stale(&mut self, now: DateTime<Utc>, max_age_secs: i64) -> Vec<(AgentId, String)> {
        let error_max_age_secs = max_age_secs.min(DEFAULT_STALE_ERROR_SESSION_SECS);
        let stale_keys: Vec<(String, AgentId, String)> = self
            .sessions
            .iter()
            .filter(|(_, s)| {
                let age_secs = (now - s.updated_at).num_seconds();
                let limit = if matches!(s.state, SessionState::Error { .. }) && s.pid.is_none() {
                    error_max_age_secs
                } else {
                    max_age_secs
                };
                age_secs > limit
            })
            .map(|(k, s)| (k.clone(), s.agent_id.clone(), s.id.clone()))
            .collect();

        let mut removed = Vec::with_capacity(stale_keys.len());
        for (key, agent_id, session_id) in stale_keys {
            self.sessions.remove(&key);
            self.prev_states.remove(&key);
            self.task_started_at.remove(&key);
            self.tool_count.remove(&key);
            self.ended_sessions.insert(key, now);
            removed.push((agent_id, session_id));
        }

        // Bound `ended_sessions` tombstone cache to 1 hour.
        self.ended_sessions
            .retain(|_, ts| (now - *ts).num_seconds() <= 3600);

        removed
    }

    /// Prunes sessions whose recorded PID is reported dead by `is_alive`.
    pub fn prune_dead_pids<F>(&mut self, is_alive: F) -> Vec<(AgentId, String)>
    where
        F: Fn(u32) -> bool,
    {
        let now = Utc::now();
        let dead_keys: Vec<(String, AgentId, String)> = self
            .sessions
            .iter()
            .filter(|(_, s)| s.pid.is_some_and(|pid| !is_alive(pid)))
            .map(|(k, s)| (k.clone(), s.agent_id.clone(), s.id.clone()))
            .collect();

        let mut removed = Vec::with_capacity(dead_keys.len());
        for (key, agent_id, session_id) in dead_keys {
            self.sessions.remove(&key);
            self.prev_states.remove(&key);
            self.task_started_at.remove(&key);
            self.tool_count.remove(&key);
            self.ended_sessions.insert(key, now);
            removed.push((agent_id, session_id));
        }
        removed
    }

    /// Prunes both stale sessions and sessions whose OS PID has exited.
    pub fn prune_stale_and_dead(
        &mut self,
        now: DateTime<Utc>,
        max_age_secs: i64,
    ) -> Vec<(AgentId, String)> {
        let mut removed = self.prune_stale(now, max_age_secs);
        removed.extend(self.prune_dead_pids(is_pid_alive));
        removed
    }

    /// Dismisses pending approvals that have clearly been handled in the terminal or IDE
    /// (session advanced out of `WaitingApproval` or ended after the approval was created).
    ///
    /// Returns the list of dismissed `request_id`s.
    pub fn reconcile_pending_approvals(&self, pending: &mut Vec<ApprovalRequest>) -> Vec<String> {
        let mut dismissed = Vec::new();
        pending.retain(|req| {
            let Some(sid) = &req.session_id else {
                return true;
            };
            let key = Self::session_key(&req.agent_id, sid);

            if let Some(ended_at) = self.ended_sessions.get(&key) {
                if *ended_at >= req.created_at {
                    dismissed.push(req.request_id.clone());
                    return false;
                }
            }

            if let Some(session) = self.sessions.get(&key) {
                let handled_elsewhere = session.state != SessionState::WaitingApproval
                    && session.updated_at >= req.created_at;
                if handled_elsewhere {
                    dismissed.push(req.request_id.clone());
                    return false;
                }
            }
            true
        });
        dismissed
    }

    /// Dismisses pending interactive questions whose owning session moved past `WaitingAnswer`
    /// or ended after the question was created.
    pub fn reconcile_pending_questions(&self, pending: &mut Vec<QuestionRequest>) -> Vec<String> {
        let mut dismissed = Vec::new();
        pending.retain(|req| {
            let Some(sid) = &req.session_id else {
                return true;
            };
            let key = Self::session_key(&req.agent_id, sid);

            if let Some(ended_at) = self.ended_sessions.get(&key) {
                if *ended_at >= req.created_at {
                    dismissed.push(req.request_id.clone());
                    return false;
                }
            }

            if let Some(session) = self.sessions.get(&key) {
                let handled_elsewhere = session.state != SessionState::WaitingAnswer
                    && session.updated_at >= req.created_at;
                if handled_elsewhere {
                    dismissed.push(req.request_id.clone());
                    return false;
                }
            }
            true
        });
        dismissed
    }

    pub fn observed_tools(&self, agent: &AgentId, id: &str) -> crate::activity::ToolSummary {
        self.tool_count
            .get(&Self::session_key(agent, id))
            .copied()
            .unwrap_or_default()
    }

    pub fn get_session(&self, agent_id: &AgentId, session_id: &str) -> Option<&AgentSession> {
        let key = Self::session_key(agent_id, session_id);
        self.sessions.get(&key)
    }

    pub fn sessions_for_agent(&self, agent_id: &AgentId) -> Vec<&AgentSession> {
        self.sessions_for_agent_at(agent_id, Utc::now())
    }

    pub fn sessions_for_agent_at(
        &self,
        agent_id: &AgentId,
        now: DateTime<Utc>,
    ) -> Vec<&AgentSession> {
        let mut list: Vec<&AgentSession> = self
            .sessions
            .values()
            .filter(|s| &s.agent_id == agent_id)
            .collect();
        list.sort_by(|a, b| {
            effective_priority_at(b, now)
                .cmp(&effective_priority_at(a, now))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    /// Produces a deterministic [`SessionFleetState`] snapshot ordered by age-aware attention priority.
    pub fn snapshot(
        &self,
        pending_approvals: Vec<ApprovalRequest>,
        pending_questions: Vec<QuestionRequest>,
    ) -> SessionFleetState {
        self.snapshot_at(pending_approvals, pending_questions, Utc::now())
    }

    /// Produces a deterministic [`SessionFleetState`] snapshot evaluated at `now`.
    pub fn snapshot_at(
        &self,
        pending_approvals: Vec<ApprovalRequest>,
        pending_questions: Vec<QuestionRequest>,
        now: DateTime<Utc>,
    ) -> SessionFleetState {
        let mut sorted: Vec<AgentSession> = self.sessions.values().cloned().collect();
        sorted.sort_by(|a, b| {
            effective_priority_at(b, now)
                .cmp(&effective_priority_at(a, now))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.agent_id.as_str().cmp(b.agent_id.as_str()))
                .then_with(|| a.id.cmp(&b.id))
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
            updated_at: Some(now),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{ActiveTool, ToolCategory};
    use crate::usage::{CostBasis, QuotaWindow, QuotaWindowKind, TelemetrySource, TokenTotals};
    use chrono::Duration;

    fn make_session(
        agent_id: AgentId,
        id: &str,
        state: SessionState,
        updated_at: DateTime<Utc>,
    ) -> AgentSession {
        AgentSession {
            id: id.into(),
            agent_id,
            state,
            active_tool: None,
            cwd: Some("/work/toprail".into()),
            project_name: Some("toprail".into()),
            git_branch: None,
            model: None,
            pid: None,
            tty: None,
            transcript_path: None,
            started_at: updated_at - Duration::seconds(30),
            updated_at,
            context: None,
            prompt_cache: None,
            subagents: Vec::new(),
            last_summary: None,
            turn_tokens: None,
            estimated_cost_usd: None,
        }
    }

    #[test]
    fn deterministic_priority_across_all_five_agents_including_compacting() {
        let mut agg = FleetAggregator::new();
        let now = Utc::now();

        let idle = make_session(AgentId::Antigravity, "s-idle", SessionState::Idle, now);
        let completed = make_session(AgentId::GeminiCli, "s-comp", SessionState::Completed, now);
        let waiting_user =
            make_session(AgentId::OpenCode, "s-wait", SessionState::WaitingUser, now);
        let thinking = make_session(AgentId::Codex, "s-think", SessionState::Thinking, now);

        let mut compacting = make_session(
            AgentId::ClaudeCode,
            "s-compact",
            SessionState::Thinking,
            now,
        );
        compacting.active_tool = Some(ActiveTool {
            name: "compact".into(),
            category: ToolCategory::Other,
            target: None,
            started_at: now,
        });

        let running = make_session(AgentId::Codex, "s-run", SessionState::RunningTool, now);
        let err = make_session(
            AgentId::GeminiCli,
            "s-err",
            SessionState::Error {
                code: AgentErrorCode::RateLimit,
            },
            now,
        );
        let answer = make_session(AgentId::OpenCode, "s-ans", SessionState::WaitingAnswer, now);
        let approval = make_session(
            AgentId::ClaudeCode,
            "s-appr",
            SessionState::WaitingApproval,
            now,
        );

        for s in [
            idle,
            completed,
            waiting_user,
            thinking,
            compacting,
            running,
            err,
            answer,
            approval,
        ] {
            agg.upsert_session_at(s, now);
        }

        let snap = agg.snapshot(Vec::new(), Vec::new());
        let ids: Vec<&str> = snap.sessions.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "s-appr",
                "s-ans",
                "s-err",
                "s-run",
                "s-compact",
                "s-think",
                "s-wait",
                "s-comp",
                "s-idle"
            ]
        );
        assert_eq!(snap.dominant_session_id.as_deref(), Some("s-appr"));
    }

    #[test]
    fn simultaneous_turns_keep_distinct_receipts_through_decisions_and_retries() {
        use crate::activity::{Journal, Receipt};
        let mut fleet = FleetAggregator::new();
        let journal = Journal::open(std::path::Path::new(":memory:")).unwrap();
        let start = Utc::now();
        let at = |seconds: i64| start + Duration::seconds(seconds);
        for (agent, category) in [
            (AgentId::Codex, ToolCategory::Shell),
            (AgentId::ClaudeCode, ToolCategory::FileRead),
        ] {
            let mut s = make_session(agent, "shared", SessionState::RunningTool, start);
            s.active_tool = Some(ActiveTool {
                name: "private-tool".into(),
                target: Some("private-argument".into()),
                category,
                started_at: start,
            });
            s.turn_tokens = Some(TokenTotals {
                output_tokens: 450,
                ..Default::default()
            });
            assert!(fleet.upsert_session_at(s.clone(), start).is_empty());
            assert!(fleet.upsert_session_at(s.clone(), at(1)).is_empty());
            s.updated_at = at(2);
            s.state = SessionState::WaitingApproval;
            s.active_tool = None;
            s.turn_tokens = None;
            assert!(fleet.upsert_session_at(s.clone(), at(2)).is_empty());
            s.state = SessionState::Thinking;
            s.updated_at = at(5);
            assert!(fleet.upsert_session_at(s, at(5)).is_empty());
        }
        let done = at(20);
        for agent in [AgentId::Codex, AgentId::ClaudeCode] {
            let s = make_session(agent, "shared", SessionState::WaitingUser, done);
            let events = fleet.upsert_session_at(s.clone(), done);
            assert_eq!(events.len(), 1);
            let receipt = Receipt::capture(&fleet, &events[0]).unwrap();
            assert_eq!(receipt.elapsed_secs, Some(20));
            assert_eq!(receipt.tools, 1);
            assert_eq!(receipt.last_output, Some(450));
            assert!(!serde_json::to_string(&receipt)
                .unwrap()
                .contains("private-"));
            assert!(journal.add(&receipt).unwrap());
            assert!(!journal.add(&receipt).unwrap());
            assert!(fleet.upsert_session_at(s, at(22)).is_empty());
        }
        let rows = journal.reviews().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].receipt.breakdown.reads, 1);
        assert_eq!(rows[1].receipt.breakdown.commands, 1);
        assert!(journal.set_handled(rows[1].id, true).unwrap());
        assert!(!journal.reviews().unwrap()[0].handled);
        let next = make_session(AgentId::Codex, "shared", SessionState::Thinking, at(30));
        fleet.upsert_session_at(next, at(30));
        let end = make_session(AgentId::Codex, "shared", SessionState::Completed, at(35));
        let events = fleet.upsert_session_at(end, at(35));
        let receipt = Receipt::capture(&fleet, &events[0]).unwrap();
        assert_eq!(receipt.elapsed_secs, Some(5));
        assert_eq!(receipt.tools, 0);
        assert_eq!(receipt.last_output, None);
        assert!(journal.add(&receipt).unwrap());
        assert_eq!(journal.reviews().unwrap().len(), 3);
    }

    #[test]
    fn emits_completion_failure_and_tracks_prompt_cache_ttl() {
        let mut agg = FleetAggregator::new();
        let t0 = Utc::now();

        let mut s = make_session(AgentId::Codex, "c1", SessionState::Thinking, t0);
        s.turn_tokens = Some(TokenTotals {
            input_tokens: 4_000,
            cache_read_tokens: 12_000,
            ..Default::default()
        });
        assert!(agg.upsert_session_at(s, t0).is_empty());

        // Cache window should be warm with 300s TTL from t0.
        assert_eq!(
            agg.active_prompt_cache_remaining(&AgentId::Codex, "c1", t0 + Duration::seconds(100)),
            Some(200)
        );
        assert_eq!(
            agg.active_prompt_cache_remaining(&AgentId::Codex, "c1", t0 + Duration::seconds(350)),
            Some(0)
        );

        // Transition Thinking -> WaitingUser emits SessionCompleted with elapsed_secs = 45.
        let t1 = t0 + Duration::seconds(45);
        let events = agg.upsert_session_at(
            make_session(AgentId::Codex, "c1", SessionState::WaitingUser, t1),
            t1,
        );
        assert_eq!(
            events,
            vec![HudEvent::SessionCompleted {
                agent_id: AgentId::Codex,
                session_id: "c1".into(),
                elapsed_secs: 45,
            }]
        );

        // Transition WaitingUser -> Error emits SessionFailed.
        let t2 = t1 + Duration::seconds(5);
        let err_events = agg.upsert_session_at(
            make_session(
                AgentId::Codex,
                "c1",
                SessionState::Error {
                    code: AgentErrorCode::ContextOverflow,
                },
                t2,
            ),
            t2,
        );
        assert_eq!(
            err_events,
            vec![HudEvent::SessionFailed {
                agent_id: AgentId::Codex,
                session_id: "c1".into(),
                code: AgentErrorCode::ContextOverflow,
            }]
        );
    }

    #[test]
    fn prunes_stale_and_dead_pids_and_reconciles_handled_elsewhere_approvals() {
        let mut agg = FleetAggregator::new();
        let t0 = Utc::now();

        let mut s_stale = make_session(
            AgentId::GeminiCli,
            "g-stale",
            SessionState::Thinking,
            t0 - Duration::minutes(45),
        );
        s_stale.pid = Some(1001);

        let mut s_dead = make_session(AgentId::ClaudeCode, "c-dead", SessionState::Idle, t0);
        s_dead.pid = Some(999_999);

        let mut s_live = make_session(
            AgentId::OpenCode,
            "o-live",
            SessionState::WaitingApproval,
            t0,
        );
        s_live.pid = Some(2002);

        agg.upsert_session_at(s_stale, t0);
        agg.upsert_session_at(s_dead, t0);
        agg.upsert_session_at(s_live, t0);

        let stale_removed = agg.prune_stale(t0, DEFAULT_STALE_SESSION_SECS);
        assert_eq!(stale_removed, vec![(AgentId::GeminiCli, "g-stale".into())]);

        let dead_removed = agg.prune_dead_pids(|pid| pid == 2002);
        assert_eq!(dead_removed, vec![(AgentId::ClaudeCode, "c-dead".into())]);
        assert_eq!(agg.session_count(), 1);

        // Create two pending approvals: one for o-live, one for c-dead (already ended).
        let mut pending = vec![
            ApprovalRequest {
                request_id: "req-live".into(),
                agent_id: AgentId::OpenCode,
                session_id: Some("o-live".into()),
                tool_name: "bash".into(),
                tool_category: ToolCategory::Shell,
                summary: Some("cargo test".into()),
                raw_args: serde_json::json!({}),
                always_allow_rule: None,
                supports_always_allow: true,
                created_at: t0,
            },
            ApprovalRequest {
                request_id: "req-ended".into(),
                agent_id: AgentId::ClaudeCode,
                session_id: Some("c-dead".into()),
                tool_name: "edit".into(),
                tool_category: ToolCategory::FileEdit,
                summary: None,
                raw_args: serde_json::json!({}),
                always_allow_rule: None,
                supports_always_allow: true,
                created_at: t0 - Duration::seconds(1),
            },
        ];

        // While o-live is still WaitingApproval, only req-ended is dismissed.
        let dismissed1 = agg.reconcile_pending_approvals(&mut pending);
        assert_eq!(dismissed1, vec!["req-ended"]);
        assert_eq!(pending.len(), 1);

        // User approves in terminal -> session transitions to RunningTool at t0 + 2s.
        let t1 = t0 + Duration::seconds(2);
        agg.upsert_session_at(
            make_session(AgentId::OpenCode, "o-live", SessionState::RunningTool, t1),
            t1,
        );
        let dismissed2 = agg.reconcile_pending_approvals(&mut pending);
        assert_eq!(dismissed2, vec!["req-live"]);
        assert!(pending.is_empty());
    }

    #[test]
    fn emits_quota_threshold_once_per_window_reset() {
        let mut agg = FleetAggregator::new();
        let now = Utc::now();
        let snap = AgentUsageSnapshot {
            agent_id: AgentId::ClaudeCode,
            windows: vec![QuotaWindow {
                id: "five_hour".into(),
                kind: QuotaWindowKind::RollingHours { hours: 5 },
                used_percent: 85.0,
                resets_at: Some(now + Duration::hours(1)),
            }],
            tokens_today: TokenTotals::default(),
            cost_today_usd: None,
            cost_basis: CostBasis::SubscriptionQuota,
            plan_tier: None,
            active_model: None,
            source: TelemetrySource::Statusline,
            updated_at: now,
        };

        let first = agg.apply_event_at(
            NormalizedAgentEvent::UsageReported {
                snapshot: snap.clone(),
            },
            now,
        );
        assert_eq!(first.len(), 1);
        assert!(matches!(
            &first[0],
            HudEvent::QuotaThresholdReached { window_id, .. } if window_id == "five_hour"
        ));

        // Same window & same threshold does not re-fire.
        let second = agg.apply_event_at(
            NormalizedAgentEvent::UsageReported { snapshot: snap },
            now + Duration::seconds(30),
        );
        assert!(second.is_empty());
    }

    #[test]
    fn fresh_error_outranks_active_while_stale_error_decays_below_healthy_and_idle() {
        let mut agg = FleetAggregator::new();
        let now = Utc::now();

        // 1. Fresh error (60s old) still outranks RunningTool and wins dominant pill.
        let fresh_err = make_session(
            AgentId::ClaudeCode,
            "err-fresh",
            SessionState::Error {
                code: AgentErrorCode::RateLimit,
            },
            now - Duration::seconds(60),
        );
        let running = make_session(
            AgentId::ClaudeCode,
            "live-run",
            SessionState::RunningTool,
            now - Duration::seconds(5),
        );
        agg.upsert_session_at(fresh_err, now);
        agg.upsert_session_at(running, now);

        let snap_fresh = agg.snapshot_at(Vec::new(), Vec::new(), now);
        assert_eq!(snap_fresh.dominant_session_id.as_deref(), Some("err-fresh"));
        assert_eq!(
            snap_fresh
                .sessions
                .iter()
                .map(|s| s.id.as_str())
                .collect::<Vec<_>>(),
            vec!["err-fresh", "live-run"]
        );

        // 2. Three stale errors (10m old) must decay below RunningTool, Thinking, WaitingUser,
        //    Completed, and Idle — never stealing dominant pill or top-3 rows.
        let mut agg2 = FleetAggregator::new();
        for i in 1..=3 {
            let stale_err = make_session(
                AgentId::ClaudeCode,
                &format!("stale-err-{i}"),
                SessionState::Error {
                    code: AgentErrorCode::Unknown,
                },
                now - Duration::minutes(10),
            );
            agg2.upsert_session_at(stale_err, now);
        }
        let s_run = make_session(
            AgentId::ClaudeCode,
            "s-run",
            SessionState::RunningTool,
            now - Duration::seconds(2),
        );
        let s_think = make_session(
            AgentId::Codex,
            "s-think",
            SessionState::Thinking,
            now - Duration::seconds(3),
        );
        let s_wait = make_session(
            AgentId::ClaudeCode,
            "s-wait",
            SessionState::WaitingUser,
            now - Duration::seconds(4),
        );
        let s_comp = make_session(
            AgentId::GeminiCli,
            "s-comp",
            SessionState::Completed,
            now - Duration::seconds(5),
        );
        let s_idle = make_session(
            AgentId::OpenCode,
            "s-idle",
            SessionState::Idle,
            now - Duration::seconds(6),
        );
        for s in [s_run, s_think, s_wait, s_comp, s_idle] {
            agg2.upsert_session_at(s, now);
        }

        let snap2 = agg2.snapshot_at(Vec::new(), Vec::new(), now);
        assert_eq!(snap2.dominant_session_id.as_deref(), Some("s-run"));
        assert_eq!(snap2.dominant_state, Some(SessionState::RunningTool));
        let ids: Vec<&str> = snap2.sessions.iter().map(|s| s.id.as_str()).collect();
        // Top-3 rows are all live healthy sessions, never stale errors.
        assert_eq!(
            &ids[..5],
            &["s-run", "s-think", "s-wait", "s-comp", "s-idle"]
        );
        assert_eq!(&ids[5..], &["stale-err-1", "stale-err-2", "stale-err-3"]);

        // Agent-filtered ordering also places healthy Claude sessions ahead of stale Claude errors.
        let claude_ids: Vec<&str> = agg2
            .sessions_for_agent_at(&AgentId::ClaudeCode, now)
            .into_iter()
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(&claude_ids[..2], &["s-run", "s-wait"]);
    }

    #[test]
    fn prunes_unattached_stale_error_and_blocks_stale_passive_resurrection() {
        let mut agg = FleetAggregator::new();
        let now = Utc::now();

        // Passive (pid: None) error older than 3 minutes is pruned by `prune_stale`.
        let stale_passive_err = make_session(
            AgentId::ClaudeCode,
            "err-passive",
            SessionState::Error {
                code: AgentErrorCode::Unknown,
            },
            now - Duration::minutes(4),
        );
        // Live-PID error older than 3 minutes is retained until PID exits or 30m elapses,
        // while still decaying in priority.
        let mut live_pid_err = make_session(
            AgentId::ClaudeCode,
            "err-live-pid",
            SessionState::Error {
                code: AgentErrorCode::Unknown,
            },
            now - Duration::minutes(4),
        );
        live_pid_err.pid = Some(4242);

        // Healthy WaitingUser session at 10m is NOT pruned by 30m limit.
        let healthy_wait = make_session(
            AgentId::ClaudeCode,
            "healthy-wait",
            SessionState::WaitingUser,
            now - Duration::minutes(10),
        );

        agg.upsert_session_at(stale_passive_err.clone(), now);
        agg.upsert_session_at(live_pid_err, now);
        agg.upsert_session_at(healthy_wait, now);

        let removed = agg.prune_stale(now, DEFAULT_STALE_SESSION_SECS);
        assert_eq!(removed, vec![(AgentId::ClaudeCode, "err-passive".into())]);
        assert_eq!(agg.session_count(), 2);

        // Re-upserting the pruned passive error with its old timestamp must NOT resurrect it.
        agg.upsert_session_at(stale_passive_err, now + Duration::seconds(5));
        assert!(agg
            .get_session(&AgentId::ClaudeCode, "err-passive")
            .is_none());

        // Passive poll with an older timestamp must NOT overwrite a newer hook state.
        let mut hook_live = make_session(
            AgentId::ClaudeCode,
            "hook-live",
            SessionState::RunningTool,
            now,
        );
        hook_live.pid = Some(7777);
        agg.upsert_session_at(hook_live, now);

        let older_passive = make_session(
            AgentId::ClaudeCode,
            "hook-live",
            SessionState::WaitingUser,
            now - Duration::seconds(2),
        );
        agg.upsert_session_at(older_passive, now + Duration::seconds(1));
        assert_eq!(
            agg.get_session(&AgentId::ClaudeCode, "hook-live")
                .unwrap()
                .state,
            SessionState::RunningTool
        );
    }
}
