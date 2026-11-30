//! Ultra-fast standalone CLI and hook sidecar (`toprail` / `toprail-hook`).
//!
//! Invoked synchronously by coding-agent hooks on every tool call. Designed to stay
//! minimal (<5ms cold start) and fail open (exit 0) when the Toprail HUD daemon is not running.

use std::str::FromStr;

use clap::{Parser, Subcommand};
use toprail_core::{runtime_file_path, AgentId};

#[derive(Debug, Parser)]
#[command(
    name = "toprail",
    version,
    about = "Cross-platform hook bridge and CLI companion for Toprail"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Forward a synchronous coding-agent hook payload from stdin to the local Toprail server.
    Hook {
        /// Agent identifier (claude_code, codex, opencode, gemini_cli, antigravity, ...).
        #[arg(long)]
        agent: String,
        /// Hook lifecycle event name (e.g. PreToolUse, PostToolUse, PermissionRequest, Stop).
        #[arg(long)]
        event: String,
    },
    /// Forward a statusline stdin JSON snapshot (e.g. Claude Code statusLine bridge).
    Statusline {
        #[arg(long, default_value = "claude_code")]
        agent: String,
    },
    /// Diagnose installed agents, hook integrations, and local Toprail loopback health.
    Doctor,
    /// Preview or install hook integrations for detected coding agents.
    Install {
        /// Restrict installation to a single agent ID.
        #[arg(long)]
        agent: Option<String>,
        /// Show planned file diffs without modifying any agent config.
        #[arg(long)]
        dry_run: bool,
    },
    /// Cleanly uninstall Toprail hook integrations and restore backups.
    Uninstall {
        /// Restrict uninstallation to a single agent ID.
        #[arg(long)]
        agent: Option<String>,
    },
}

pub fn run_cli() -> i32 {
    let cli = Cli::parse();
    match cli.command {
        Commands::Hook { agent, event } => {
            let _agent_id = AgentId::from_str(&agent).unwrap_or(AgentId::Custom(agent));
            let _ = event;
            // Stage 2B: read stdin JSON, load `runtime_file_path()`, POST to `127.0.0.1:<port>`,
            // fail open with exit 0 if Toprail HUD is not running.
            0
        }
        Commands::Statusline { agent } => {
            let _agent_id = AgentId::from_str(&agent).unwrap_or(AgentId::Custom(agent));
            0
        }
        Commands::Doctor => {
            let runtime_path = runtime_file_path();
            println!(
                "{}",
                serde_json::json!({
                    "runtime_file": runtime_path.display().to_string(),
                    "runtime_present": runtime_path.exists(),
                    "status": "skeleton_ready"
                })
            );
            0
        }
        Commands::Install { agent, dry_run } => {
            let _ = (agent, dry_run);
            0
        }
        Commands::Uninstall { agent } => {
            let _ = agent;
            0
        }
    }
}
