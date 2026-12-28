use std::collections::HashMap;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use toprail_core::{
    AgentAdapter, AgentDescriptor, AgentId, AgentSession, AgentUsageSnapshot, CoreError,
    HookInstallContext, InstallReport, NormalizedAgentEvent, RawHookEvent, ResumeOptions,
    SessionHistoryEntry, SpawnSpec,
};

use crate::antigravity::AntigravityAdapter;
use crate::claude_code::ClaudeCodeAdapter;
use crate::codex::CodexAdapter;
use crate::common::is_stale_passive_error;
use crate::cursor::CursorAdapter;
use crate::gemini_cli::GeminiCliAdapter;
use crate::kiro::KiroAdapter;
use crate::opencode::OpenCodeAdapter;
use crate::workbuddy::WorkBuddyAdapter;

/// Central registry holding all active [`AgentAdapter`] implementations as equal first-class
/// citizens (Claude Code, Codex, OpenCode, Gemini CLI, Antigravity, WorkBuddy, Cursor, Kiro,
/// plus custom adapters).
#[derive(Default)]
pub struct AdapterRegistry {
    adapters: HashMap<AgentId, Arc<dyn AgentAdapter>>,
    order: Vec<AgentId>,
}

impl AdapterRegistry {
    /// Builds the default registry with all 8 first-class adapters in equal parity.
    pub fn with_defaults() -> Self {
        let mut reg = Self::default();
        reg.register(Arc::new(ClaudeCodeAdapter::new()));
        reg.register(Arc::new(CodexAdapter::new()));
        reg.register(Arc::new(OpenCodeAdapter::new()));
        reg.register(Arc::new(GeminiCliAdapter::new()));
        reg.register(Arc::new(AntigravityAdapter::new()));
        reg.register(Arc::new(WorkBuddyAdapter::new()));
        reg.register(Arc::new(CursorAdapter::new()));
        reg.register(Arc::new(KiroAdapter::new()));
        reg
    }

    pub fn register(&mut self, adapter: Arc<dyn AgentAdapter>) {
        let id = adapter.id();
        if !self.adapters.contains_key(&id) {
            self.order.push(id.clone());
        }
        self.adapters.insert(id, adapter);
    }

    pub fn get(&self, id: &AgentId) -> Option<Arc<dyn AgentAdapter>> {
        self.adapters.get(id).cloned()
    }

    pub fn all(&self) -> Vec<Arc<dyn AgentAdapter>> {
        self.order
            .iter()
            .filter_map(|id| self.adapters.get(id).cloned())
            .collect()
    }

    /// Returns descriptors for all registered agents in deterministic registration order.
    pub fn descriptors(&self) -> Vec<AgentDescriptor> {
        self.all().into_iter().map(|a| a.descriptor()).collect()
    }

    /// Detects and returns descriptors only for agents currently installed on the host.
    pub fn detect_installed(&self) -> Vec<AgentDescriptor> {
        self.descriptors()
            .into_iter()
            .filter(|d| d.installed)
            .collect()
    }

    /// Dispatches a raw hook payload to the matching registered adapter for normalization.
    pub async fn normalize_hook_event(&self, raw: RawHookEvent) -> Option<NormalizedAgentEvent> {
        let adapter = self.get(&raw.agent_id)?;
        adapter.normalize_hook_event(raw).await
    }

    /// Polls passive live sessions across all registered adapters and sorts by recency.
    pub async fn poll_all_passive_sessions(&self) -> Vec<AgentSession> {
        let now = Utc::now();
        let mut sessions = Vec::new();
        for adapter in self.all() {
            sessions.extend(adapter.poll_passive_sessions().await);
        }
        sessions.retain(|s| !is_stale_passive_error(&s.state, s.updated_at, now));
        sessions.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.agent_id.as_str().cmp(b.agent_id.as_str()))
                .then_with(|| a.id.cmp(&b.id))
        });
        sessions
    }

    /// Collects safe, zero-scraping usage/quota telemetry across all registered agents.
    pub async fn fetch_all_usage_telemetry(&self) -> HashMap<AgentId, AgentUsageSnapshot> {
        let mut map = HashMap::new();
        for adapter in self.all() {
            if let Some(snapshot) = adapter.fetch_usage_telemetry().await {
                map.insert(adapter.id(), snapshot);
            }
        }
        map
    }

    /// Aggregates historical sessions across all registered adapters equally, sorted newest first.
    pub async fn scan_all_session_history(
        &self,
        since: Option<DateTime<Utc>>,
    ) -> Vec<SessionHistoryEntry> {
        let mut entries = Vec::new();
        for adapter in self.all() {
            entries.extend(adapter.scan_session_history(since).await);
        }
        entries.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.agent_id.as_str().cmp(b.agent_id.as_str()))
                .then_with(|| a.id.cmp(&b.id))
        });
        entries
    }

    /// Builds a safe resume [`SpawnSpec`] by delegating to the entry's owning adapter.
    pub fn build_resume_command(
        &self,
        entry: &SessionHistoryEntry,
        opts: &ResumeOptions,
    ) -> Option<SpawnSpec> {
        let adapter = self.get(&entry.agent_id)?;
        adapter.build_resume_command(entry, opts)
    }

    /// Generates dry-run install previews across all registered adapters.
    pub async fn preview_install_all(
        &self,
        ctx: &HookInstallContext,
    ) -> Vec<Result<InstallReport, CoreError>> {
        let mut reports = Vec::with_capacity(self.order.len());
        for adapter in self.all() {
            reports.push(adapter.preview_install(ctx).await);
        }
        reports
    }

    /// Installs hook/statusline integrations across all registered adapters.
    pub async fn install_all(
        &self,
        ctx: &HookInstallContext,
    ) -> Vec<Result<InstallReport, CoreError>> {
        let mut reports = Vec::with_capacity(self.order.len());
        for adapter in self.all() {
            if adapter.descriptor().installed {
                reports.push(adapter.install_integration(ctx).await);
            }
        }
        reports
    }

    /// Uninstalls Toprail integrations across all registered adapters.
    pub async fn uninstall_all(
        &self,
        ctx: &HookInstallContext,
    ) -> Vec<Result<InstallReport, CoreError>> {
        let mut reports = Vec::with_capacity(self.order.len());
        for adapter in self.all() {
            reports.push(adapter.uninstall_integration(ctx).await);
        }
        reports
    }

    /// Installs Toprail integration for a single targeted agent.
    pub async fn install_for(
        &self,
        agent_id: &AgentId,
        ctx: &HookInstallContext,
    ) -> Result<InstallReport, CoreError> {
        let adapter = self.get(agent_id).ok_or_else(|| CoreError::NotFound {
            resource: format!("adapter:{agent_id}"),
        })?;
        if !adapter.descriptor().installed {
            return Err(CoreError::NotFound {
                resource: format!("agent:{agent_id}"),
            });
        }
        adapter.install_integration(ctx).await
    }

    /// Uninstalls Toprail integration for a single targeted agent.
    pub async fn uninstall_for(
        &self,
        agent_id: &AgentId,
        ctx: &HookInstallContext,
    ) -> Result<InstallReport, CoreError> {
        let adapter = self.get(agent_id).ok_or_else(|| CoreError::NotFound {
            resource: format!("adapter:{agent_id}"),
        })?;
        adapter.uninstall_integration(ctx).await
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use chrono::Duration;
    use rusqlite::Connection;
    use serde_json::json;
    use toprail_core::{InstallStatus, SessionState};

    use super::*;

    fn temp_root(prefix: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "toprail-{prefix}-{}",
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[tokio::test]
    async fn residual_data_and_our_own_hook_never_prove_installation() {
        let root = temp_root("residual");
        let absent = Some(root.join("removed-bin"));
        let mut reg = AdapterRegistry::default();
        std::fs::create_dir_all(root.join("config")).unwrap();
        std::fs::write(root.join("settings.json"), "{}").unwrap();
        std::fs::write(root.join("hooks.json"), r#"{"hooks":{"PreToolUse":[{"hooks":[{"type":"command","command":"toprail-hook hook"}]}]}}"#).unwrap();
        reg.register(Arc::new(
            ClaudeCodeAdapter::with_paths(root.clone(), root.clone())
                .with_binary_override(absent.clone()),
        ));
        reg.register(Arc::new(
            CodexAdapter::with_paths(root.clone()).with_binary_override(absent.clone()),
        ));
        reg.register(Arc::new(
            OpenCodeAdapter::with_paths(vec![], root.clone()).with_binary_override(absent.clone()),
        ));
        reg.register(Arc::new(
            GeminiCliAdapter::with_paths(root.clone()).with_binary_override(absent.clone()),
        ));
        reg.register(Arc::new(
            AntigravityAdapter::with_paths(root.clone(), root.clone())
                .with_binary_override(absent.clone()),
        ));
        reg.register(Arc::new(
            WorkBuddyAdapter::with_paths(root.clone()).with_binary_override(absent.clone()),
        ));
        reg.register(Arc::new(
            CursorAdapter::with_paths(root.clone(), root.clone())
                .with_binary_override(absent.clone()),
        ));
        reg.register(Arc::new(
            KiroAdapter::with_paths(root.clone(), root.join("cli.db"), root.clone())
                .with_binary_override(absent),
        ));
        let descriptors = reg.descriptors();
        assert_eq!(descriptors.len(), 8);
        assert!(descriptors
            .iter()
            .all(|d| !d.installed && d.binary_path.is_none()));
        assert!(reg.detect_installed().is_empty());
        // The user can still remove the leftover Hook without reinstalling the agent.
        assert!(
            descriptors
                .iter()
                .find(|d| d.id == AgentId::Codex)
                .unwrap()
                .integration_installed
        );
        let ctx = HookInstallContext {
            hook_binary_path: root.join("toprail-hook"),
            server_port: 0,
            dry_run: false,
            enable_statusline: true,
        };
        assert!(reg.install_all(&ctx).await.is_empty());
        assert!(reg.install_for(&AgentId::Codex, &ctx).await.is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn default_registry_exposes_all_eight_agents_equally() {
        let reg = AdapterRegistry::with_defaults();
        let ids: Vec<AgentId> = reg.descriptors().into_iter().map(|d| d.id).collect();
        assert_eq!(ids, AgentId::ALL.to_vec());
    }

    #[tokio::test]
    async fn unified_registry_dispatches_hooks_aggregates_history_and_installs_all_five() {
        let root = temp_root("registry-e2e");
        let cfg = root.join("toprail-cfg");
        let now = Utc::now();

        // 1. Seed Claude fixture
        let claude_dir = root.join(".claude");
        let claude_proj = claude_dir.join("projects/demo");
        std::fs::create_dir_all(&claude_proj).unwrap();
        std::fs::write(
            claude_proj.join("c-1.jsonl"),
            format!(
                "{}\n{}\n",
                json!({
                    "type": "user",
                    "sessionId": "c-1",
                    "cwd": "/repo/demo",
                    "timestamp": (now - Duration::minutes(5)).to_rfc3339(),
                    "message": { "content": "Claude task" }
                }),
                json!({
                    "type": "assistant",
                    "sessionId": "c-1",
                    "cwd": "/repo/demo",
                    "timestamp": (now - Duration::minutes(4)).to_rfc3339(),
                    "message": { "id": "m1", "model": "claude-sonnet-4-6", "usage": { "input_tokens": 1000, "output_tokens": 200 }, "content": [{ "type": "text", "text": "Done" }] }
                })
            ),
        )
        .unwrap();

        // 2. Seed Codex fixture
        let codex_dir = root.join(".codex");
        let codex_sess = codex_dir.join("sessions/2026/11/30");
        std::fs::create_dir_all(&codex_sess).unwrap();
        std::fs::write(
            codex_sess.join("rollout-2026-11-30-x-1.jsonl"),
            format!(
                "{}\n{}\n",
                json!({ "timestamp": (now - Duration::minutes(3)).to_rfc3339(), "type": "session_meta", "payload": { "id": "x-1", "cwd": "/repo/demo" } }),
                json!({ "timestamp": (now - Duration::minutes(3)).to_rfc3339(), "type": "event_msg", "payload": { "type": "user_message", "message": "Codex task" } })
            ),
        )
        .unwrap();

        // 3. Seed OpenCode SQLite fixture
        let oc_cfg = root.join("opencode-cfg");
        std::fs::create_dir_all(&oc_cfg).unwrap();
        let oc_db = root.join("opencode.db");
        {
            let conn = Connection::open(&oc_db).unwrap();
            conn.execute_batch(
                "CREATE TABLE session (id TEXT PRIMARY KEY, directory TEXT, title TEXT, time_created INTEGER, time_updated INTEGER);
                 CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, data TEXT);",
            )
            .unwrap();
            let ms = (now - Duration::minutes(2)).timestamp_millis();
            conn.execute(
                "INSERT INTO session VALUES ('oc-1', '/repo/demo', 'OpenCode task', ?1, ?1)",
                rusqlite::params![ms],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO message VALUES ('m1', 'oc-1', ?1)",
                rusqlite::params![
                    json!({ "modelID": "gpt-5", "tokens": { "input": 500, "output": 100 } })
                        .to_string()
                ],
            )
            .unwrap();
        }

        // 4. Seed Gemini CLI fixture
        let gemini_home = root.join(".gemini-cli");
        let gem_chats = gemini_home.join("tmp/h1/chats");
        std::fs::create_dir_all(&gem_chats).unwrap();
        std::fs::write(
            gem_chats.join("session-g-1.json"),
            serde_json::to_string(&json!({
                "sessionId": "g-1",
                "cwd": "/repo/demo",
                "startTime": (now - Duration::minutes(1)).to_rfc3339(),
                "lastUpdated": (now - Duration::minutes(1)).to_rfc3339(),
                "messages": [
                    { "type": "user", "content": "Gemini task" },
                    { "type": "gemini", "model": "gemini-2.5-flash", "content": "All set", "tokens": { "input": 1000, "output": 300, "cached": 0, "thoughts": 0, "tool": 0 } }
                ]
            }))
            .unwrap(),
        )
        .unwrap();

        // 5. Seed Antigravity brain transcript fixture
        let agy_gemini = root.join(".gemini-agy");
        let agy_logs = agy_gemini.join("antigravity/brain/a-1/.system_generated/logs");
        std::fs::create_dir_all(&agy_logs).unwrap();
        std::fs::write(
            agy_logs.join("transcript.jsonl"),
            format!(
                "{}\n{}\n",
                json!({ "timestamp": now.to_rfc3339(), "type": "USER_INPUT", "cwd": "/repo/demo", "text": "Antigravity task" }),
                json!({ "timestamp": now.to_rfc3339(), "type": "PLANNER_RESPONSE", "model": "gemini-4-pro", "input_tokens": 2000, "output_tokens": 500, "text": "Ready" })
            ),
        )
        .unwrap();

        let bin = Some(std::env::current_exe().unwrap());
        let mut reg = AdapterRegistry::default();
        reg.register(Arc::new(
            ClaudeCodeAdapter::with_paths(claude_dir, cfg.clone())
                .with_binary_override(bin.clone()),
        ));
        reg.register(Arc::new(
            CodexAdapter::with_paths(codex_dir).with_binary_override(bin.clone()),
        ));
        reg.register(Arc::new(
            OpenCodeAdapter::with_paths(vec![oc_db], oc_cfg).with_binary_override(bin.clone()),
        ));
        reg.register(Arc::new(
            GeminiCliAdapter::with_paths(gemini_home).with_binary_override(bin.clone()),
        ));
        reg.register(Arc::new(
            AntigravityAdapter::with_paths(agy_gemini, cfg).with_binary_override(bin),
        ));

        // Installed agents have executable evidence independent of session fixtures.
        assert_eq!(reg.detect_installed().len(), 5);

        // Unified history aggregation spans all 5 agents ordered newest-first
        let history = reg.scan_all_session_history(None).await;
        assert_eq!(history.len(), 5);
        assert_eq!(history[0].agent_id, AgentId::Antigravity);
        assert_eq!(history[1].agent_id, AgentId::GeminiCli);
        assert_eq!(history[2].agent_id, AgentId::OpenCode);
        assert_eq!(history[3].agent_id, AgentId::Codex);
        assert_eq!(history[4].agent_id, AgentId::ClaudeCode);

        // Unified hook dispatch across all 5 agents
        let hook_cases = [
            (
                AgentId::ClaudeCode,
                "UserPromptSubmit",
                json!({ "session_id": "s1" }),
            ),
            (
                AgentId::Codex,
                "UserPromptSubmit",
                json!({ "session_id": "s2" }),
            ),
            (
                AgentId::OpenCode,
                "session.status",
                json!({ "sessionID": "s3", "status": "busy" }),
            ),
            (
                AgentId::GeminiCli,
                "BeforeAgent",
                json!({ "session_id": "s4" }),
            ),
            (
                AgentId::Antigravity,
                "PreInvocation",
                json!({ "conversationId": "s5" }),
            ),
        ];
        for (agent_id, event_name, payload) in hook_cases {
            let norm = reg
                .normalize_hook_event(RawHookEvent {
                    agent_id: agent_id.clone(),
                    event_name: event_name.into(),
                    session_id: None,
                    pid: None,
                    cwd: None,
                    received_at: now,
                    payload,
                })
                .await
                .unwrap();
            assert!(matches!(
                norm,
                NormalizedAgentEvent::SessionUpdated { ref session }
                    if session.agent_id == agent_id && session.state == SessionState::Thinking
            ));
        }

        // Unified preview + install across all 5 adapters
        let ctx = HookInstallContext {
            hook_binary_path: PathBuf::from("/usr/local/bin/toprail-hook"),
            server_port: 0,
            dry_run: false,
            enable_statusline: true,
        };
        let previews = reg.preview_install_all(&ctx).await;
        assert_eq!(previews.len(), 5);
        for rep in previews {
            let rep = rep.unwrap();
            assert_eq!(rep.status, InstallStatus::PreviewOnly);
            assert!(!rep.changes.is_empty());
        }

        let installed = reg.install_all(&ctx).await;
        assert_eq!(installed.len(), 5);
        for rep in installed {
            let rep = rep.unwrap();
            assert_eq!(rep.status, InstallStatus::Installed);
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}
