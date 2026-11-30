use async_trait::async_trait;
use chrono::{DateTime, Utc};
use toprail_core::{
    AgentAdapter, AgentCapabilities, AgentDescriptor, AgentId, AgentSession, AgentUsageSnapshot,
    CoreError, HookInstallContext, InstallReport, InstallStatus, NormalizedAgentEvent,
    RawHookEvent, ResumeOptions, SessionHistoryEntry, SpawnSpec,
};

/// First-class adapter for Claude Code (`~/.claude/settings.json`, statusLine, JSONL transcripts).
#[derive(Debug, Default)]
pub struct ClaudeCodeAdapter;

impl ClaudeCodeAdapter {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl AgentAdapter for ClaudeCodeAdapter {
    fn id(&self) -> AgentId {
        AgentId::ClaudeCode
    }

    fn descriptor(&self) -> AgentDescriptor {
        let binary_path = which::which("claude")
            .ok()
            .map(|p| p.to_string_lossy().into_owned());
        AgentDescriptor {
            id: self.id(),
            icon_key: "claude_code".into(),
            accent_token: "agent-claude".into(),
            capabilities: AgentCapabilities {
                live_status: true,
                tool_detail: true,
                bidirectional_approval: true,
                interactive_questions: true,
                context_window: true,
                prompt_cache_ttl: true,
                rate_limit_quota: true,
                token_cost_telemetry: true,
                session_history: true,
                session_resume: true,
                terminal_focus: true,
                subagent_tracking: true,
            },
            installed: binary_path.is_some(),
            integration_installed: false,
            version: None,
            binary_path,
        }
    }

    async fn normalize_hook_event(&self, _raw: RawHookEvent) -> Option<NormalizedAgentEvent> {
        None
    }

    async fn poll_passive_sessions(&self) -> Vec<AgentSession> {
        Vec::new()
    }

    async fn fetch_usage_telemetry(&self) -> Option<AgentUsageSnapshot> {
        None
    }

    async fn scan_session_history(
        &self,
        _since: Option<DateTime<Utc>>,
    ) -> Vec<SessionHistoryEntry> {
        Vec::new()
    }

    fn build_resume_command(
        &self,
        entry: &SessionHistoryEntry,
        opts: &ResumeOptions,
    ) -> Option<SpawnSpec> {
        let mut args = vec!["--resume".into(), entry.id.clone()];
        args.extend(opts.extra_args.clone());
        Some(SpawnSpec {
            program: "claude".into(),
            args,
            cwd: Some(entry.cwd.clone()),
            env: Default::default(),
        })
    }

    async fn install_integration(
        &self,
        ctx: &HookInstallContext,
    ) -> Result<InstallReport, CoreError> {
        Ok(InstallReport {
            agent_id: self.id(),
            status: if ctx.dry_run {
                InstallStatus::PreviewOnly
            } else {
                InstallStatus::SkippedNotFound
            },
            changes: Vec::new(),
        })
    }

    async fn uninstall_integration(
        &self,
        _ctx: &HookInstallContext,
    ) -> Result<InstallReport, CoreError> {
        Ok(InstallReport {
            agent_id: self.id(),
            status: InstallStatus::Uninstalled,
            changes: Vec::new(),
        })
    }
}
