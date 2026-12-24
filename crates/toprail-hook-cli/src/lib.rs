//! Ultra-fast standalone CLI and hook sidecar (`toprail` / `toprail-hook`).
//!
//! Invoked synchronously by coding-agent hooks on every tool call. Designed to stay
//! minimal (`<5ms` cold start, zero async runtime / zero external HTTP crates) and
//! strictly fail open (exit `0`) whenever the Toprail HUD daemon is not running.

pub mod doctor;
pub mod hook;
pub mod http_client;
pub mod installer;
pub mod runtime;
pub mod statusline;

#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::io;

use clap::{Parser, Subcommand};

use crate::doctor::{run_doctor, DoctorOptions};
use crate::hook::{run_hook, HookOptions};
use crate::installer::{run_install, run_uninstall, InstallOptions};
use crate::statusline::{run_statusline, StatuslineOptions};

#[derive(Debug, Parser)]
#[command(
    name = "toprail",
    version,
    about = "Cross-platform hook bridge, statusline proxy, and doctor CLI for Toprail"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Forward a synchronous coding-agent hook payload from stdin to the local Toprail server.
    Hook {
        /// Agent identifier (claude-code, codex, opencode, gemini-cli, antigravity, workbuddy, cursor, kiro, ...).
        #[arg(long)]
        agent: String,
        /// Hook lifecycle event name (e.g. PreToolUse, PostToolUse, PermissionRequest, BeforeTool, Stop).
        #[arg(long)]
        event: String,
        /// Hold the connection open for interactive HUD approval / question response (fail-open on timeout/defer).
        #[arg(long)]
        blocking: bool,
    },
    /// Forward a statusline stdin JSON snapshot and transparently pipe stdin bytes to any backed-up statusLine command.
    Statusline {
        /// Agent identifier (default: claude_code).
        #[arg(long, default_value = "claude_code")]
        agent: String,
        /// Optional explicit passthrough command overriding `original_statusline.json`.
        #[arg(long)]
        passthrough: Option<String>,
    },
    /// Diagnose runtime.json permissions, loopback /v1/health latency, agent hook status, and SQLite DB.
    Doctor {
        /// Output structured JSON instead of a human-readable diagnostic table.
        #[arg(long)]
        json: bool,
    },
    /// Safely merge-install hook integrations for detected coding agents without clobbering user config.
    Install {
        /// Target agent ID (`claude-code`, `codex`, `opencode`, `gemini-cli`, `antigravity`, `workbuddy`, `cursor`, `kiro`, or `all`).
        #[arg(long)]
        agent: Option<String>,
        /// Show planned changes without modifying any agent config files.
        #[arg(long)]
        dry_run: bool,
        /// Emit machine-readable JSON install reports.
        #[arg(long)]
        json: bool,
    },
    /// Cleanly uninstall Toprail hook integrations and restore backed-up statusLine commands.
    Uninstall {
        /// Target agent ID (`claude-code`, `codex`, `opencode`, `gemini-cli`, `antigravity`, `workbuddy`, `cursor`, `kiro`, or `all`).
        #[arg(long)]
        agent: Option<String>,
        /// Preview removals without modifying any files.
        #[arg(long)]
        dry_run: bool,
        /// Emit machine-readable JSON uninstall reports.
        #[arg(long)]
        json: bool,
    },
}

/// Entrypoint for the `toprail` binary.
pub fn run_cli() -> i32 {
    run_with_args(std::env::args_os(), io::stdin().lock(), io::stdout().lock())
}

/// Entrypoint for the `toprail-hook` binary.
///
/// Accepts both `toprail-hook hook --agent ... --event ...` and direct shorthand
/// `toprail-hook --agent ... --event ...`.
pub fn run_hook_binary() -> i32 {
    let mut args: Vec<OsString> = std::env::args_os().collect();
    if let Some(first) = args.get(1).and_then(|s| s.to_str()) {
        if first == "--agent" || first == "--event" || first == "--blocking" {
            args.insert(1, OsString::from("hook"));
        }
    }
    run_with_args(args, io::stdin().lock(), io::stdout().lock())
}

/// Testable CLI runner operating over arbitrary argument lists and I/O streams.
pub fn run_with_args<I, T, R, W>(args: I, stdin: R, stdout: W) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
    R: io::Read,
    W: io::Write,
{
    let cli = match Cli::try_parse_from(args) {
        Ok(parsed) => parsed,
        Err(err) => {
            let _ = err.print();
            return err.exit_code();
        }
    };

    match cli.command {
        Commands::Hook {
            agent,
            event,
            blocking,
        } => {
            let opts = HookOptions::from_env(agent, event, blocking);
            run_hook(&opts, stdin, stdout)
        }
        Commands::Statusline { agent, passthrough } => {
            let opts = StatuslineOptions::from_env(agent, passthrough);
            run_statusline(&opts, stdin, stdout)
        }
        Commands::Doctor { json } => {
            let opts = DoctorOptions::from_env(json);
            run_doctor(&opts, stdout)
        }
        Commands::Install {
            agent,
            dry_run,
            json,
        } => {
            let opts = InstallOptions::from_env(agent, dry_run, json);
            run_install(&opts, stdout)
        }
        Commands::Uninstall {
            agent,
            dry_run,
            json,
        } => {
            let opts = InstallOptions::from_env(agent, dry_run, json);
            run_uninstall(&opts, stdout)
        }
    }
}
