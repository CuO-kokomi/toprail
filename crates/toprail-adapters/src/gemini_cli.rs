use async_trait::async_trait;
use chrono::{DateTime, Utc};
use toprail_core::{
    AgentAdapter, AgentCapabilities, AgentDescriptor, AgentId, AgentSession, AgentUsageSnapshot,
    CoreError, HookInstallContext, InstallReport, InstallStatus, NormalizedAgentEvent,
    RawHookEvent, ResumeOptions, SessionHistoryEntry, SpawnSpec,
};

/// First-class adapter for Google Gemini CLI (`~/.gemini/settings.json` hooks & `chats/session-*.json`).
#[derive(Debug, Default)]
pub struct GeminiCliAdapter;

impl GeminiCliAdapter {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl AgentAdapter for GeminiCliAdapter {
    fn id(&self) -> AgentId {
        AgentId::GeminiCli
    }

    fn descriptor(&self) -> AgentDescriptor {
        let binary_path = which::which("gemini")
            .ok()
            .map(|p| p.to_string_lossy().into_owned());
        AgentDescriptor {
            id: self.id(),
            icon_key: "gemini_cli".into(),
            accent_token: "agent-gemini".into(),
            capabilities: AgentCapabilities {
                live_status: true,
                tool_detail: true,
                bidirectional_approval: true,
                interactive_questions: false,
                context_window: true,
                prompt_cache_ttl: false,
                rate_limit_quota: false,
                token_cost_telemetry: true,
                session_history: true,
                session_resume: true,
                terminal_focus: true,
                subagent_tracking: false,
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
            program: "gemini".into(),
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
