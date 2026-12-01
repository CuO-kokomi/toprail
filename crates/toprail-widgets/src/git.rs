use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use chrono::Utc;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::time::timeout;
use toprail_core::{CoreError, GitChangedFile, GitFileStatus, GitStatusSnapshot};

/// Default timeout for each async `git` command invocation so the UI never hangs.
pub const DEFAULT_GIT_TIMEOUT: Duration = Duration::from_secs(5);

/// Aggregate diff line statistics parsed from `git diff --shortstat` or `--numstat`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct GitDiffStats {
    pub files_changed: u32,
    pub insertions: u32,
    pub deletions: u32,
}

/// Combined Git inspection payload returning both the canonical [`GitStatusSnapshot`]
/// and aggregate `+added / -removed` line statistics.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct GitInspectionResult {
    pub snapshot: GitStatusSnapshot,
    pub diff_stats: GitDiffStats,
}

/// Parsed fields from `git status --porcelain=v2 --branch`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedPorcelainV2 {
    pub branch: Option<String>,
    pub oid: Option<String>,
    pub detached_head: bool,
    pub ahead: u32,
    pub behind: u32,
    pub staged_count: u32,
    pub unstaged_count: u32,
    pub untracked_count: u32,
    pub changed_files: Vec<GitChangedFile>,
}

/// Git status companion auto-synced to the dominant active agent session's `cwd`,
/// with manual pinned-repository override and `.git` file watching.
#[derive(Debug, Clone)]
pub struct GitWidgetService {
    pinned_dir: Option<String>,
    command_timeout: Duration,
}

impl Default for GitWidgetService {
    fn default() -> Self {
        Self {
            pinned_dir: None,
            command_timeout: DEFAULT_GIT_TIMEOUT,
        }
    }
}

impl GitWidgetService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_timeout(command_timeout: Duration) -> Self {
        Self {
            pinned_dir: None,
            command_timeout,
        }
    }

    /// Pins a repository directory manually, overriding active-session `cwd` auto-sync.
    /// Pass `None` (or an empty/whitespace string) to return to auto-sync mode.
    pub fn pin_directory(&mut self, dir: Option<String>) {
        self.pinned_dir = dir.and_then(|d| {
            let trimmed = d.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        });
    }

    pub fn pinned_directory(&self) -> Option<&str> {
        self.pinned_dir.as_deref()
    }

    /// Resolves which directory to inspect, preferring manual pin over active agent `cwd`.
    /// Returns `(directory, pinned_manually, synced_session_id)`.
    pub fn resolve_target(
        &self,
        active_session_cwd: Option<&Path>,
        active_session_id: Option<&str>,
    ) -> Option<(PathBuf, bool, Option<String>)> {
        if let Some(pinned) = &self.pinned_dir {
            return Some((PathBuf::from(pinned), true, None));
        }
        active_session_cwd.map(|cwd| {
            (
                cwd.to_path_buf(),
                false,
                active_session_id.map(ToString::to_string),
            )
        })
    }

    /// Inspects a directory directly and returns its [`GitStatusSnapshot`].
    pub async fn inspect(&self, dir: &Path) -> Result<GitStatusSnapshot, CoreError> {
        let pinned = self
            .pinned_dir
            .as_deref()
            .is_some_and(|p| Path::new(p) == dir);
        Ok(self.inspect_dir_detailed(dir, pinned, None).await?.snapshot)
    }

    /// Auto-follows active agent `cwd` unless a repository is manually pinned.
    pub async fn inspect_synced(
        &self,
        active_session_cwd: Option<&Path>,
        active_session_id: Option<&str>,
    ) -> Result<GitStatusSnapshot, CoreError> {
        Ok(self
            .inspect_detailed(active_session_cwd, active_session_id)
            .await?
            .snapshot)
    }

    /// Auto-follows active agent `cwd` (or manual pin) and returns both snapshot and aggregate diff stats.
    pub async fn inspect_detailed(
        &self,
        active_session_cwd: Option<&Path>,
        active_session_id: Option<&str>,
    ) -> Result<GitInspectionResult, CoreError> {
        let Some((dir, pinned_manually, synced_session_id)) =
            self.resolve_target(active_session_cwd, active_session_id)
        else {
            return Ok(GitInspectionResult {
                snapshot: GitStatusSnapshot {
                    is_repo: false,
                    pinned_manually: false,
                    updated_at: Some(Utc::now()),
                    ..GitStatusSnapshot::default()
                },
                diff_stats: GitDiffStats::default(),
            });
        };

        self.inspect_dir_detailed(&dir, pinned_manually, synced_session_id)
            .await
    }

    async fn inspect_dir_detailed(
        &self,
        dir: &Path,
        pinned_manually: bool,
        synced_session_id: Option<String>,
    ) -> Result<GitInspectionResult, CoreError> {
        if !dir.exists() {
            return Ok(GitInspectionResult {
                snapshot: GitStatusSnapshot {
                    is_repo: false,
                    pinned_manually,
                    synced_session_id,
                    updated_at: Some(Utc::now()),
                    ..GitStatusSnapshot::default()
                },
                diff_stats: GitDiffStats::default(),
            });
        }

        // First verify whether `dir` is inside a Git working tree and resolve the repository root.
        let root_out = run_git(dir, &["rev-parse", "--show-toplevel"], self.command_timeout).await;
        let repo_root = match root_out {
            Ok(Some(out)) if !out.trim().is_empty() => out.trim().to_string(),
            Ok(_) => {
                return Ok(GitInspectionResult {
                    snapshot: GitStatusSnapshot {
                        is_repo: false,
                        pinned_manually,
                        synced_session_id,
                        updated_at: Some(Utc::now()),
                        ..GitStatusSnapshot::default()
                    },
                    diff_stats: GitDiffStats::default(),
                });
            }
            Err(err) => return Err(err),
        };

        let root_path = PathBuf::from(&repo_root);
        let repo_name = root_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string());

        // Run status, diff shortstat/numstat (unstaged + staged), and last commit subject concurrently.
        let (
            status_res,
            unstaged_short_res,
            staged_short_res,
            unstaged_num_res,
            staged_num_res,
            log_res,
        ) = tokio::join!(
            run_git(
                &root_path,
                &[
                    "-c",
                    "core.quotepath=false",
                    "status",
                    "--porcelain=v2",
                    "--branch"
                ],
                self.command_timeout,
            ),
            run_git(&root_path, &["diff", "--shortstat"], self.command_timeout,),
            run_git(
                &root_path,
                &["diff", "--cached", "--shortstat"],
                self.command_timeout,
            ),
            run_git(
                &root_path,
                &["-c", "core.quotepath=false", "diff", "--numstat"],
                self.command_timeout,
            ),
            run_git(
                &root_path,
                &[
                    "-c",
                    "core.quotepath=false",
                    "diff",
                    "--cached",
                    "--numstat"
                ],
                self.command_timeout,
            ),
            run_git(
                &root_path,
                &["log", "-1", "--pretty=%s"],
                self.command_timeout,
            ),
        );

        let status_stdout = status_res?.unwrap_or_default();
        let mut parsed = parse_porcelain_v2(&status_stdout);

        let unstaged_short = unstaged_short_res
            .ok()
            .flatten()
            .map(|s| parse_diff_shortstat(&s))
            .unwrap_or_default();
        let staged_short = staged_short_res
            .ok()
            .flatten()
            .map(|s| parse_diff_shortstat(&s))
            .unwrap_or_default();

        let unstaged_num = unstaged_num_res
            .ok()
            .flatten()
            .map(|s| parse_diff_numstat(&s))
            .unwrap_or_default();
        let staged_num = staged_num_res
            .ok()
            .flatten()
            .map(|s| parse_diff_numstat(&s))
            .unwrap_or_default();

        // Populate per-file insertions/deletions on changed files.
        for file in &mut parsed.changed_files {
            let map = if file.staged {
                &staged_num
            } else {
                &unstaged_num
            };
            if let Some(&(ins, del)) = map.get(&file.path) {
                file.insertions = Some(ins);
                file.deletions = Some(del);
            }
        }

        let diff_stats = GitDiffStats {
            files_changed: unstaged_short
                .files_changed
                .saturating_add(staged_short.files_changed),
            insertions: unstaged_short
                .insertions
                .saturating_add(staged_short.insertions),
            deletions: unstaged_short
                .deletions
                .saturating_add(staged_short.deletions),
        };

        let last_commit_subject = log_res
            .ok()
            .flatten()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let snapshot = GitStatusSnapshot {
            is_repo: true,
            repo_name,
            repo_root: Some(repo_root),
            branch: parsed.branch,
            detached_head: parsed.detached_head,
            ahead: parsed.ahead,
            behind: parsed.behind,
            staged_count: parsed.staged_count,
            unstaged_count: parsed.unstaged_count,
            untracked_count: parsed.untracked_count,
            last_commit_subject,
            pinned_manually,
            synced_session_id,
            changed_files: parsed.changed_files,
            updated_at: Some(Utc::now()),
        };

        Ok(GitInspectionResult {
            snapshot,
            diff_stats,
        })
    }

    /// Watches `.git/HEAD` and `.git/index` inside `repo_root` using `notify` so callers
    /// can trigger event-driven refreshes instead of blind polling.
    pub fn watch_repo<F>(repo_root: &Path, on_change: F) -> Result<RecommendedWatcher, CoreError>
    where
        F: Fn() + Send + 'static,
    {
        let git_dir = repo_root.join(".git");
        let watch_target = if git_dir.is_dir() {
            git_dir
        } else {
            repo_root.to_path_buf()
        };

        let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
            if let Ok(event) = res {
                let relevant = event.paths.iter().any(|p| {
                    p.file_name().is_some_and(|name| {
                        name == "HEAD" || name == "index" || name == "MERGE_HEAD"
                    }) || p.components().any(|c| c.as_os_str() == "refs")
                });
                if relevant {
                    on_change();
                }
            }
        })
        .map_err(|e| CoreError::Io(std::io::Error::other(e.to_string())))?;

        watcher
            .watch(&watch_target, RecursiveMode::NonRecursive)
            .map_err(|e| CoreError::Io(std::io::Error::other(e.to_string())))?;

        Ok(watcher)
    }
}

async fn run_git(
    dir: &Path,
    args: &[&str],
    cmd_timeout: Duration,
) -> Result<Option<String>, CoreError> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = match timeout(cmd_timeout, cmd.output()).await {
        Ok(Ok(out)) => out,
        Ok(Err(err)) => {
            if err.kind() == std::io::ErrorKind::NotFound {
                return Err(CoreError::NotFound {
                    resource: "git".into(),
                });
            }
            return Err(CoreError::Io(err));
        }
        Err(_) => {
            return Err(CoreError::Io(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "git_command_timed_out",
            )));
        }
    };

    if output.status.success() {
        Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned()))
    } else {
        Ok(None)
    }
}

/// Parses output of `git status --porcelain=v2 --branch`.
pub fn parse_porcelain_v2(output: &str) -> ParsedPorcelainV2 {
    let mut parsed = ParsedPorcelainV2::default();

    for line in output.lines() {
        if let Some(rest) = line.strip_prefix("# branch.oid ") {
            let oid = rest.trim();
            if oid != "(initial)" && !oid.is_empty() {
                parsed.oid = Some(oid.to_string());
            }
        } else if let Some(rest) = line.strip_prefix("# branch.head ") {
            let head = rest.trim();
            if head == "(detached)" {
                parsed.detached_head = true;
            } else if !head.is_empty() {
                parsed.detached_head = false;
                parsed.branch = Some(head.to_string());
            }
        } else if let Some(rest) = line.strip_prefix("# branch.ab ") {
            for token in rest.split_whitespace() {
                if let Some(ahead) = token.strip_prefix('+') {
                    if let Ok(n) = ahead.parse::<u32>() {
                        parsed.ahead = n;
                    }
                } else if let Some(behind) = token.strip_prefix('-') {
                    if let Ok(n) = behind.parse::<u32>() {
                        parsed.behind = n;
                    }
                }
            }
        } else if let Some(rest) = line.strip_prefix("1 ") {
            // 1 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <path>
            let mut parts = rest.splitn(8, ' ');
            let Some(xy) = parts.next() else { continue };
            let Some(path) = parts.nth(6) else { continue };
            push_xy_entries(&mut parsed, xy, path, false);
        } else if let Some(rest) = line.strip_prefix("2 ") {
            // 2 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <X><score> <path>\t<origPath>
            let mut parts = rest.splitn(9, ' ');
            let Some(xy) = parts.next() else { continue };
            let Some(path_pair) = parts.nth(7) else {
                continue;
            };
            let path = path_pair.split('\t').next().unwrap_or(path_pair);
            push_xy_entries(&mut parsed, xy, path, true);
        } else if let Some(rest) = line.strip_prefix("u ") {
            // u <XY> <sub> <m1> <m2> <m3> <mW> <h1> <h2> <h3> <path>
            let mut parts = rest.splitn(10, ' ');
            let Some(path) = parts.nth(9) else { continue };
            parsed.unstaged_count = parsed.unstaged_count.saturating_add(1);
            parsed.changed_files.push(GitChangedFile {
                path: path.to_string(),
                status: GitFileStatus::Conflicted,
                staged: false,
                insertions: None,
                deletions: None,
            });
        } else if let Some(path) = line.strip_prefix("? ") {
            parsed.untracked_count = parsed.untracked_count.saturating_add(1);
            parsed.changed_files.push(GitChangedFile {
                path: path.to_string(),
                status: GitFileStatus::Untracked,
                staged: false,
                insertions: None,
                deletions: None,
            });
        }
    }

    if parsed.detached_head && parsed.branch.is_none() {
        parsed.branch = parsed
            .oid
            .as_deref()
            .map(|oid| oid.chars().take(7).collect::<String>());
    }

    parsed
}

fn push_xy_entries(parsed: &mut ParsedPorcelainV2, xy: &str, path: &str, is_rename_entry: bool) {
    let mut chars = xy.chars();
    let x = chars.next().unwrap_or('.');
    let y = chars.next().unwrap_or('.');

    if x != '.' {
        parsed.staged_count = parsed.staged_count.saturating_add(1);
        parsed.changed_files.push(GitChangedFile {
            path: path.to_string(),
            status: map_porcelain_code(x, is_rename_entry),
            staged: true,
            insertions: None,
            deletions: None,
        });
    }

    if y != '.' {
        parsed.unstaged_count = parsed.unstaged_count.saturating_add(1);
        parsed.changed_files.push(GitChangedFile {
            path: path.to_string(),
            status: map_porcelain_code(y, false),
            staged: false,
            insertions: None,
            deletions: None,
        });
    }
}

fn map_porcelain_code(code: char, is_rename_entry: bool) -> GitFileStatus {
    match code {
        'A' => GitFileStatus::Added,
        'D' => GitFileStatus::Deleted,
        'R' | 'C' => GitFileStatus::Renamed,
        'U' => GitFileStatus::Conflicted,
        _ if is_rename_entry => GitFileStatus::Renamed,
        _ => GitFileStatus::Modified,
    }
}

/// Parses `git diff --shortstat` output such as:
/// ` 3 files changed, 42 insertions(+), 11 deletions(-)`
pub fn parse_diff_shortstat(output: &str) -> GitDiffStats {
    let mut stats = GitDiffStats::default();
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return stats;
    }

    for part in trimmed.split(',') {
        let part = part.trim();
        let count = part
            .split_whitespace()
            .next()
            .and_then(|num| num.parse::<u32>().ok());
        let Some(n) = count else { continue };
        if part.contains("file") {
            stats.files_changed = n;
        } else if part.contains("insertion") {
            stats.insertions = n;
        } else if part.contains("deletion") {
            stats.deletions = n;
        }
    }

    stats
}

/// Parses `git diff --numstat` output (`<added>\t<removed>\t<path>`) into a per-file map.
pub fn parse_diff_numstat(output: &str) -> HashMap<String, (u32, u32)> {
    let mut map = HashMap::new();
    for line in output.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(ins_s), Some(del_s), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        // Binary files report `-\t-\t<path>`
        let (Ok(ins), Ok(del)) = (ins_s.parse::<u32>(), del_s.parse::<u32>()) else {
            continue;
        };
        map.insert(path.to_string(), (ins, del));
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command as StdCommand;

    #[test]
    fn parses_porcelain_v2_branch_counts_and_files() {
        let sample = "\
# branch.oid 1234567890abcdef1234567890abcdef12345678
# branch.head feat/toprail-widgets
# branch.upstream origin/feat/toprail-widgets
# branch.ab +3 -1
1 M. N... 100644 100644 100644 aaaaaaa bbbbbbb src/main.rs
1 .M N... 100644 100644 100644 aaaaaaa bbbbbbb src/file with spaces.rs
1 AM N... 000000 100644 100644 0000000 bbbbbbb src/both.rs
2 R. N... 100644 100644 100644 aaaaaaa bbbbbbb R100 src/new_name.rs\tsrc/old_name.rs
u UU N... 100644 100644 100644 100644 aaaaaaa bbbbbbb ccccccc src/conflict.rs
? notes/todo.md
! target/debug/app
";

        let parsed = parse_porcelain_v2(sample);
        assert_eq!(parsed.branch.as_deref(), Some("feat/toprail-widgets"));
        assert!(!parsed.detached_head);
        assert_eq!(parsed.ahead, 3);
        assert_eq!(parsed.behind, 1);
        assert_eq!(parsed.staged_count, 3); // main.rs, both.rs (A), new_name.rs (R)
        assert_eq!(parsed.unstaged_count, 3); // file with spaces, both.rs (M), conflict.rs
        assert_eq!(parsed.untracked_count, 1); // notes/todo.md

        assert!(parsed.changed_files.iter().any(|f| {
            f.path == "src/file with spaces.rs" && f.status == GitFileStatus::Modified && !f.staged
        }));
        assert!(parsed.changed_files.iter().any(|f| {
            f.path == "src/new_name.rs" && f.status == GitFileStatus::Renamed && f.staged
        }));
        assert!(parsed.changed_files.iter().any(|f| {
            f.path == "src/conflict.rs" && f.status == GitFileStatus::Conflicted && !f.staged
        }));
        assert!(parsed.changed_files.iter().any(|f| {
            f.path == "notes/todo.md" && f.status == GitFileStatus::Untracked && !f.staged
        }));
        // Ignored entries must not appear.
        assert!(!parsed
            .changed_files
            .iter()
            .any(|f| f.path.contains("target/debug")));
    }

    #[test]
    fn parses_detached_head_using_short_oid() {
        let sample = "\
# branch.oid abcdef1234567890
# branch.head (detached)
";
        let parsed = parse_porcelain_v2(sample);
        assert!(parsed.detached_head);
        assert_eq!(parsed.branch.as_deref(), Some("abcdef1"));
    }

    #[test]
    fn parses_diff_shortstat_variants() {
        assert_eq!(
            parse_diff_shortstat(" 3 files changed, 42 insertions(+), 11 deletions(-)\n"),
            GitDiffStats {
                files_changed: 3,
                insertions: 42,
                deletions: 11,
            }
        );
        assert_eq!(
            parse_diff_shortstat(" 1 file changed, 7 insertions(+)\n"),
            GitDiffStats {
                files_changed: 1,
                insertions: 7,
                deletions: 0,
            }
        );
        assert_eq!(
            parse_diff_shortstat(" 2 files changed, 5 deletions(-)\n"),
            GitDiffStats {
                files_changed: 2,
                insertions: 0,
                deletions: 5,
            }
        );
        assert_eq!(parse_diff_shortstat(""), GitDiffStats::default());
    }

    #[test]
    fn pin_directory_overrides_active_session_cwd() {
        let mut svc = GitWidgetService::new();
        let active = Path::new("/tmp/agent-project");

        let (dir, pinned, sid) = svc.resolve_target(Some(active), Some("sess-1")).unwrap();
        assert_eq!(dir, active);
        assert!(!pinned);
        assert_eq!(sid.as_deref(), Some("sess-1"));

        svc.pin_directory(Some("/tmp/pinned-repo".into()));
        let (dir, pinned, sid) = svc.resolve_target(Some(active), Some("sess-1")).unwrap();
        assert_eq!(dir, Path::new("/tmp/pinned-repo"));
        assert!(pinned);
        assert_eq!(sid, None);

        svc.pin_directory(Some("   ".into()));
        assert_eq!(svc.pinned_directory(), None);
    }

    #[tokio::test]
    async fn inspects_real_temp_git_repository() {
        let temp_dir =
            std::env::temp_dir().join(format!("toprail-git-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();

        let run = |args: &[&str]| {
            let status = StdCommand::new("git")
                .arg("-C")
                .arg(&temp_dir)
                .args(args)
                .env("GIT_AUTHOR_NAME", "Toprail Test")
                .env("GIT_AUTHOR_EMAIL", "test@toprail.dev")
                .env("GIT_COMMITTER_NAME", "Toprail Test")
                .env("GIT_COMMITTER_EMAIL", "test@toprail.dev")
                .output()
                .expect("git invocation failed");
            assert!(
                status.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&status.stderr)
            );
        };

        run(&["init", "-b", "main"]);
        std::fs::write(temp_dir.join("hello.txt"), "line1\nline2\n").unwrap();
        run(&["add", "hello.txt"]);
        run(&["commit", "-m", "feat: initial commit"]);

        // Modify tracked file & add untracked file.
        std::fs::write(temp_dir.join("hello.txt"), "line1\nline2\nline3\n").unwrap();
        std::fs::write(temp_dir.join("untracked.txt"), "draft\n").unwrap();

        let svc = GitWidgetService::new();
        let detailed = svc
            .inspect_detailed(Some(&temp_dir), Some("session-42"))
            .await
            .unwrap();

        assert!(detailed.snapshot.is_repo);
        assert_eq!(detailed.snapshot.branch.as_deref(), Some("main"));
        assert_eq!(
            detailed.snapshot.last_commit_subject.as_deref(),
            Some("feat: initial commit")
        );
        assert_eq!(detailed.snapshot.unstaged_count, 1);
        assert_eq!(detailed.snapshot.untracked_count, 1);
        assert_eq!(
            detailed.snapshot.synced_session_id.as_deref(),
            Some("session-42")
        );
        assert_eq!(detailed.diff_stats.insertions, 1);
        assert_eq!(detailed.diff_stats.deletions, 0);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
