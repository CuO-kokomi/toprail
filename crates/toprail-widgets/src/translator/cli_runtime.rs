//! A desktop launcher may not supply the PATH that npm shims need.
//! Resolve the CLI and its interpreter with the same, child-only environment.
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use tokio::io::{AsyncRead, AsyncReadExt};
use toprail_core::CoreError;

use super::LocalCliKind;

pub(super) struct CliRuntime {
    pub binary: PathBuf,
    pub path: OsString,
}

impl CliRuntime {
    pub fn discover(cli: LocalCliKind) -> Result<Self, CoreError> {
        let mut dirs = Vec::new();
        if let Some(home) = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            for subdir in [
                ".local/bin",
                ".npm-global/bin",
                ".volta/bin",
                ".local/share/pnpm",
                ".nvm/current/bin",
                ".bun/bin",
            ] {
                dirs.push(home.join(subdir));
            }
            if cli == LocalCliKind::Claude {
                dirs.push(home.join(".claude/local"));
            }
            #[cfg(target_os = "macos")]
            dirs.push(home.join("Library/pnpm"));
        }
        if let Some(bin) = std::env::var_os("NVM_BIN") {
            dirs.push(PathBuf::from(bin));
        }
        #[cfg(unix)]
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
        #[cfg(windows)]
        {
            for (var, subdir) in [
                ("APPDATA", "npm"),
                ("ProgramFiles", "nodejs"),
                ("LOCALAPPDATA", "pnpm"),
            ] {
                if let Some(root) = std::env::var_os(var) {
                    dirs.push(PathBuf::from(root).join(subdir));
                }
            }
            if let Some(root) = std::env::var_os("LOCALAPPDATA") {
                dirs.push(PathBuf::from(root).join("Programs").join(cli.binary_name()));
            }
        }
        Self::resolve(cli, std::env::var_os("PATH").as_deref(), dirs)
    }

    pub(super) fn resolve(
        cli: LocalCliKind,
        inherited: Option<&OsStr>,
        fallback: Vec<PathBuf>,
    ) -> Result<Self, CoreError> {
        // Respect the user's existing runtime. Never search the translation
        // working directory, invoke a login shell or edit the host process PATH.
        let mut dirs = Vec::new();
        for dir in inherited
            .into_iter()
            .flat_map(std::env::split_paths)
            .chain(fallback)
        {
            if dir.is_absolute() && !dirs.contains(&dir) && std::env::join_paths([&dir]).is_ok() {
                dirs.push(dir);
            }
        }
        let path = std::env::join_paths(&dirs).map_err(std::io::Error::other)?;
        let name = cli.binary_name();
        let binary = which::which_in_global(name, Some(&path))
            .ok()
            .and_then(|mut paths| paths.find(|p| p.is_absolute()))
            .ok_or_else(|| CoreError::AgentNotInstalled { agent: name.into() })?;
        Ok(Self { binary, path })
    }
}

/// A Unix executable may still be open for writing just after an update.
/// ETXTBSY means exec did not start the CLI. Never retry child exits, I/O
/// after launch, or any other failure: a translation must only be sent once.
pub(super) async fn spawn_ready<T>(
    mut spawn: impl FnMut() -> std::io::Result<T>,
) -> std::io::Result<T> {
    #[cfg(unix)]
    for delay_ms in [10, 30, 60] {
        match spawn() {
            Err(e) if e.raw_os_error() == Some(libc::ETXTBSY) => {
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            }
            result => return result,
        }
    }
    spawn()
}

/// Drain concurrently with stdout: Codex can echo a large prompt to stderr.
/// Do not log, persist or forward raw diagnostics (which may contain source text).
pub(super) async fn diagnostic(mut stderr: impl AsyncRead + Unpin) -> Option<&'static str> {
    let mut first = [0u8; 4096];
    let mut len = 0;
    while len < first.len() {
        match stderr.read(&mut first[len..]).await {
            Ok(0) | Err(_) => break,
            Ok(n) => len += n,
        }
    }
    let message = String::from_utf8_lossy(&first[..len]).to_ascii_lowercase();
    let issue = if message.contains("node")
        && ["no such file", "not found", "not recognized"]
            .iter()
            .any(|s| message.contains(s))
    {
        Some("local_cli_node_missing")
    } else if [
        "not logged in",
        "please log in",
        "authentication required",
        "codex login",
    ]
    .iter()
    .any(|s| message.contains(s))
    {
        Some("local_cli_login_required")
    } else {
        None
    };
    let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;
    issue
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::translator::{LocalAgentCliEngine, TranslationEngineKind, TranslationRequest};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::time::Duration;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("Toprail CLI {}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&root).unwrap();
            Self(root)
        }

        fn write(&self, name: &str, script: &str) {
            let file = self.0.join(name);
            fs::write(&file, script).unwrap();
            fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
        }

        async fn translate(&self, text: &str) -> Result<String, CoreError> {
            let cli = LocalCliKind::Codex;
            let runtime = CliRuntime::resolve(
                cli,
                Some(OsStr::new(":/nonexistent:.")),
                vec![self.0.clone()],
            )?;
            let mut engine = LocalAgentCliEngine::new(true, cli);
            engine.work_dir = self.0.join("work");
            let req = TranslationRequest {
                text: text.to_owned(),
                target_lang: "zh-CN".into(),
                source_lang: Some("en".into()),
                engine: TranslationEngineKind::LocalAgentCli,
                preset_id: Some("local_codex".into()),
                model: None,
                base_url: None,
            };
            tokio::time::timeout(
                Duration::from_secs(8),
                engine.run_cli(cli, runtime, &req, None),
            )
            .await
            .expect("local translator deadlocked")
            .map(|r| r.translated_text)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn only_busy_exec_retries_and_stops_after_success_or_the_limit() {
        for (code, busy_attempts, expected_calls) in [
            (libc::ETXTBSY, 0, 1),
            (libc::ETXTBSY, 2, 3),
            (libc::ETXTBSY, 10, 4),
            (libc::EACCES, 1, 1),
            (libc::ENOENT, 1, 1),
        ] {
            let mut calls = 0;
            let result = spawn_ready(|| {
                calls += 1;
                if calls <= busy_attempts {
                    Err(std::io::Error::from_raw_os_error(code))
                } else {
                    Ok(())
                }
            })
            .await;
            assert_eq!(calls, expected_calls);
            assert_eq!(result.is_ok(), calls > busy_attempts);
            if let Err(err) = result {
                assert_eq!(err.raw_os_error(), Some(code));
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn translation_starts_once_after_the_executable_writer_closes() {
        let dir = Fixture::new();
        dir.write("codex", "#!/bin/sh\necho start >> launches\necho ready\n");
        let writer = fs::OpenOptions::new()
            .write(true)
            .open(dir.0.join("codex"))
            .unwrap();
        // Keep the file open through the first spawn, then release it during backoff.
        let (result, ()) = tokio::join!(biased; dir.translate("sample"), async {
            drop(writer);
        });
        assert_eq!(result.unwrap(), "ready");
        assert_eq!(
            fs::read_to_string(dir.0.join("work/launches")).unwrap(),
            "start\n"
        );
    }

    #[test]
    fn respects_existing_paths_and_skips_relative_or_non_executable_entries() {
        let first = Fixture::new();
        let fallback = Fixture::new();
        fallback.write("codex", "#!/bin/sh\nexit 0\n");
        let inherited =
            std::env::join_paths([Path::new("."), &first.0, Path::new(""), &first.0]).unwrap();
        let resolve = || {
            CliRuntime::resolve(
                LocalCliKind::Codex,
                Some(&inherited),
                vec![fallback.0.clone()],
            )
            .unwrap()
        };
        fs::write(first.0.join("codex"), "not executable").unwrap();
        assert_eq!(resolve().binary, fallback.0.join("codex"));
        first.write("codex", "#!/bin/sh\nexit 0\n");
        assert_eq!(resolve().binary, first.0.join("codex"));
        assert_eq!(
            std::env::split_paths(&resolve().path).collect::<Vec<_>>(),
            [first.0.clone(), fallback.0.clone()]
        );
        assert!(matches!(
            CliRuntime::resolve(LocalCliKind::Gemini, None, vec![fallback.0.clone()]),
            Err(CoreError::AgentNotInstalled { .. })
        ));
    }

    #[tokio::test]
    async fn finder_path_runs_npm_codex_and_drains_verbose_stderr_without_leaking_text() {
        let dir = Fixture::new();
        dir.write("codex", "#!/usr/bin/env node\n");
        // Like npm, env must find the interpreter in the CLI's fallback directory.
        // Fill stderr before reading a large stdin to exercise concurrent draining.
        dir.write(
            "node",
            r#"#!/bin/sh
set -eu
test "$2" = exec
test "$3" = --ephemeral
test "$CODEX_DISABLE_HOOKS" = 1
/bin/dd if=/dev/zero bs=4096 count=128 >&2
/usr/bin/grep -q 'Hello from Toprail' || exit 2
printf '你好\n'
"#,
        );
        let text = "Hello from Toprail".repeat(10000);
        assert_eq!(dir.translate(&text).await.unwrap(), "你好");
    }

    #[tokio::test]
    async fn missing_node_and_nonzero_exit_never_return_partial_output_or_raw_errors() {
        let dir = Fixture::new();
        dir.write("codex", "#!/usr/bin/env node\n");
        let err = dir.translate("Hi").await.unwrap_err();
        assert!(err.to_string().contains("local_cli_node_missing"), "{err}");
        for (script, message) in [
            (
                "echo partial; echo private-info >&2; exit 127",
                "local_cli_exit_127",
            ),
            (
                "echo 'not logged in: private-info' >&2; exit 1",
                "local_cli_login_required",
            ),
            ("echo partial; exit 2", "local_cli_exit_2"),
            ("exit 0", "local_cli_empty_output"),
        ] {
            // Do not rewrite a previously executed program between cases.
            let dir = Fixture::new();
            dir.write("codex", &format!("#!/bin/sh\n{script}\n"));
            let err = dir.translate("sample").await.unwrap_err().to_string();
            assert_eq!(err, format!("io error: {message}"));
        }
    }
}
