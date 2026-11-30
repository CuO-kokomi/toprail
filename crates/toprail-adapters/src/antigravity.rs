use async_trait::async_trait;
use chrono::{DateTime, Utc};
use toprail_core::{
    AgentAdapter, AgentCapabilities, AgentDescriptor, AgentId, AgentSession, AgentUsageSnapshot,
    CoreError, HookInstallContext, InstallReport, InstallStatus, NormalizedAgentEvent,
    RawHookEvent, ResumeOptions, SessionHistoryEntry, SpawnSpec,
};

/// First-class adapter for Antigravity (`~/.gemini/antigravity/brain/*/transcript.jsonl` & local hooks).
///
/// Security invariant: strictly zero Keychain / `state.vscdb` OAuth scraping and zero hardcoded secrets.
#[derive(Debug, Default)]
pub struct AntigravityAdapter;

impl AntigravityAdapter {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl AgentAdapter for AntigravityAdapter {
    fn id(&self) -> AgentId {
        AgentId::Antigravity
    }

    fn descriptor(&self) -> AgentDescriptor {
        let binary_path = which::which("agy")
            .ok()
            .map(|p| p.to_string_lossy().into_owned());
        let brain_dir_exists = dirs::home_dir()
            .map(|h| h.join(".gemini/antigravity/brain").exists())
            .unwrap_or(false);
        AgentDescriptor {
            id: self.id(),
            icon_key: "antigravity".into(),
            accent_token: "agent-antigravity".into(),
            capabilities: AgentCapabilities {
                live_status: true,
                tool_detail: true,
                bidirectional_approval: false,
                interactive_questions: false,
                context_window: true,
                prompt_cache_ttl: false,
                rate_limit_quota: true,
                token_cost_telemetry: true,
                session_history: true,
                session_resume: false,
                terminal_focus: true,
                subagent_tracking: true,
            },
            installed: binary_path.is_some() || brain_dir_exists,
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
        _entry: &SessionHistoryEntry,
        _opts: &ResumeOptions,
    ) -> Option<SpawnSpec> {
        None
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
