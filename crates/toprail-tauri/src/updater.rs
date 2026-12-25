//! Zero-key GitHub Releases auto-updater for Toprail (`CuO-kokomi/toprail`).
//!
//! Checks `https://api.github.com/repos/CuO-kokomi/toprail/releases/latest`, verifies
//! downloaded installers against `SHA256SUMS.txt` when present, and performs native
//! platform replacement + relaunch on macOS (`.dmg` -> `.app`) and Windows (NSIS `.exe`).

use std::path::Path;
#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

use crate::runtime::{quit_app_cleanly, EVENT_UPDATE_STATUS};
use crate::state::AppState;

pub const GITHUB_REPO: &str = "CuO-kokomi/toprail";
pub const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/CuO-kokomi/toprail/releases/latest";
pub const GITHUB_LATEST_RELEASE_WEB: &str = "https://github.com/CuO-kokomi/toprail/releases/latest";
pub const GITHUB_RELEASES_PAGE: &str = "https://github.com/CuO-kokomi/toprail/releases";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const CHECK_MAX_ATTEMPTS: usize = 3;
const DOWNLOAD_MAX_ATTEMPTS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdatePhase {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Verifying,
    Installing,
    ReadyToRestart,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct UpdateStatus {
    pub current_version: String,
    pub phase: UpdatePhase,
    pub latest_version: Option<String>,
    pub release_notes: Option<String>,
    pub release_url: Option<String>,
    pub published_at: Option<String>,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub checksum_url: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub progress_percent: Option<u8>,
    pub last_checked_at: Option<String>,
    pub error: Option<String>,
}

impl Default for UpdateStatus {
    fn default() -> Self {
        Self {
            current_version: CURRENT_VERSION.to_string(),
            phase: UpdatePhase::Idle,
            latest_version: None,
            release_notes: None,
            release_url: Some(GITHUB_RELEASES_PAGE.to_string()),
            published_at: None,
            asset_name: None,
            asset_url: None,
            checksum_url: None,
            downloaded_bytes: 0,
            total_bytes: None,
            progress_percent: None,
            last_checked_at: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("Toprail/{CURRENT_VERSION}"))
        .connect_timeout(Duration::from_secs(12))
        .read_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|e| format!("http_client_error: {e}"))
}

fn build_no_redirect_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("Toprail/{CURRENT_VERSION}"))
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(12))
        .read_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|e| format!("http_client_error: {e}"))
}

fn build_download_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("Toprail/{CURRENT_VERSION}"))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(45))
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| format!("http_client_error: {e}"))
}

fn set_and_emit_status(app: &AppHandle, state: &AppState, status: UpdateStatus) {
    if let Ok(mut guard) = state.update_status.lock() {
        *guard = status.clone();
    }
    let _ = app.emit(EVENT_UPDATE_STATUS, &status);
}

/// Parses a semver-ish version string (e.g. `v1.2.3`, `1.2.3-rc.1`) into `(major, minor, patch, is_prerelease)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64, bool)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (c, !p.is_empty()),
        None => (trimmed, false),
    };
    let core = core.split('+').next().unwrap_or(core);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch, pre))
}

/// Returns `true` if `latest` is strictly newer than `current`.
pub fn is_newer_version(latest: &str, current: &str) -> bool {
    let (Some(l), Some(c)) = (parse_semver(latest), parse_semver(current)) else {
        return false;
    };
    match (l.0, l.1, l.2).cmp(&(c.0, c.1, c.2)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => c.3 && !l.3,
    }
}

fn select_platform_asset(assets: &[GithubAsset]) -> Option<&GithubAsset> {
    select_asset_for_target(assets, std::env::consts::OS, std::env::consts::ARCH)
}

fn select_asset_for_target<'a>(
    assets: &'a [GithubAsset],
    os: &str,
    arch: &str,
) -> Option<&'a GithubAsset> {
    match os {
        "macos" => {
            let arch_tokens: &[&str] = if arch == "aarch64" {
                &["aarch64", "arm64"]
            } else {
                &["x64", "x86_64", "intel"]
            };
            assets
                .iter()
                .find(|a| {
                    let lower = a.name.to_ascii_lowercase();
                    lower.ends_with(".dmg") && arch_tokens.iter().any(|t| lower.contains(t))
                })
                .or_else(|| {
                    assets
                        .iter()
                        .find(|a| a.name.to_ascii_lowercase().ends_with(".dmg"))
                })
        }
        "windows" => assets
            .iter()
            .find(|a| {
                let lower = a.name.to_ascii_lowercase();
                lower.ends_with("-setup.exe") || lower.ends_with("setup.exe")
            })
            .or_else(|| {
                assets
                    .iter()
                    .find(|a| a.name.to_ascii_lowercase().ends_with(".msi"))
            }),
        "linux" => {
            let arch_tokens: &[&str] = if arch == "aarch64" {
                &["arm64", "aarch64"]
            } else {
                &["amd64", "x86_64", "x64"]
            };
            assets
                .iter()
                .find(|a| {
                    let lower = a.name.to_ascii_lowercase();
                    lower.ends_with(".appimage") && arch_tokens.iter().any(|t| lower.contains(t))
                })
                .or_else(|| {
                    assets.iter().find(|a| {
                        let lower = a.name.to_ascii_lowercase();
                        lower.ends_with(".deb") && arch_tokens.iter().any(|t| lower.contains(t))
                    })
                })
                .or_else(|| {
                    assets
                        .iter()
                        .find(|a| a.name.to_ascii_lowercase().ends_with(".appimage"))
                })
                .or_else(|| {
                    assets
                        .iter()
                        .find(|a| a.name.to_ascii_lowercase().ends_with(".deb"))
                })
        }
        _ => None,
    }
}

fn find_checksum_asset(assets: &[GithubAsset]) -> Option<&GithubAsset> {
    assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower == "sha256sums.txt" || lower == "checksums.txt"
    })
}

fn parse_expected_sha256(sums_text: &str, asset_name: &str) -> Option<String> {
    for line in sums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        let file_base = Path::new(file)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(file);
        if file_base.eq_ignore_ascii_case(asset_name) && hash.len() == 64 {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Checks GitHub Releases for a newer version of Toprail and updates `AppState::update_status`.
pub async fn check_for_updates(app: &AppHandle, state: &Arc<AppState>) -> UpdateStatus {
    if state
        .update_in_flight
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return state
            .update_status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
    }

    let previous = state
        .update_status
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    set_and_emit_status(
        app,
        state,
        UpdateStatus {
            phase: UpdatePhase::Checking,
            error: None,
            ..previous
        },
    );

    let result = fetch_latest_release().await;
    let checked_at = Utc::now().to_rfc3339();

    let next = match result {
        Ok(release) => {
            let latest_clean = release.tag_name.trim_start_matches(['v', 'V']).to_string();
            let newer = is_newer_version(&latest_clean, CURRENT_VERSION);
            let asset = select_platform_asset(&release.assets);
            let checksum = find_checksum_asset(&release.assets);
            let release_url = if release.html_url.is_empty() {
                GITHUB_RELEASES_PAGE.to_string()
            } else {
                release.html_url
            };

            UpdateStatus {
                current_version: CURRENT_VERSION.to_string(),
                phase: if newer {
                    UpdatePhase::Available
                } else {
                    UpdatePhase::UpToDate
                },
                latest_version: Some(latest_clean),
                release_notes: release.body.map(|b| b.chars().take(1200).collect()),
                release_url: Some(release_url),
                published_at: release.published_at,
                asset_name: asset.map(|a| a.name.clone()),
                asset_url: asset.map(|a| a.browser_download_url.clone()),
                checksum_url: checksum.map(|c| c.browser_download_url.clone()),
                downloaded_bytes: 0,
                total_bytes: None,
                progress_percent: None,
                last_checked_at: Some(checked_at),
                error: None,
            }
        }
        Err(err) => {
            tracing::warn!(error = %err, "GitHub release update check failed");
            let prev = state
                .update_status
                .lock()
                .map(|s| s.clone())
                .unwrap_or_default();
            UpdateStatus {
                current_version: CURRENT_VERSION.to_string(),
                phase: UpdatePhase::Error,
                last_checked_at: Some(checked_at),
                error: Some(err),
                ..prev
            }
        }
    };

    set_and_emit_status(app, state, next.clone());
    state.update_in_flight.store(false, Ordering::SeqCst);
    next
}

/// Extracts the release tag (e.g. `v1.2.0`) from a GitHub `/releases/tag/<tag>` redirect URL.
fn parse_release_tag_from_redirect_url(location: &str) -> Option<String> {
    let trimmed = location.trim();
    let (_, after) = trimmed.rsplit_once("/releases/tag/")?;
    let tag = after.split(['?', '#', '/']).next().unwrap_or("").trim();
    if tag.is_empty() || parse_semver(tag).is_none() {
        return None;
    }
    Some(tag.to_string())
}

/// Builds a deterministic [`GithubRelease`] from a verified tag when `api.github.com` is
/// rate-limited (HTTP 403/429) or unreachable, using GitHub's official release asset URLs.
fn synthesize_release_from_tag(tag_name: &str) -> GithubRelease {
    let clean_ver = tag_name.trim().trim_start_matches(['v', 'V']);
    let base = format!("https://github.com/{GITHUB_REPO}/releases/download/{tag_name}");
    let names = [
        format!("Toprail_{clean_ver}_aarch64.dmg"),
        format!("Toprail_{clean_ver}_x64.dmg"),
        format!("Toprail_{clean_ver}_x64-setup.exe"),
        format!("Toprail_{clean_ver}_x64_en-US.msi"),
        format!("Toprail_{clean_ver}_amd64.AppImage"),
        format!("Toprail_{clean_ver}_amd64.deb"),
        format!("Toprail_{clean_ver}_arm64.deb"),
        "SHA256SUMS.txt".to_string(),
    ];
    let assets = names
        .into_iter()
        .map(|name| GithubAsset {
            browser_download_url: format!("{base}/{name}"),
            name,
        })
        .collect();
    GithubRelease {
        tag_name: tag_name.to_string(),
        html_url: format!("https://github.com/{GITHUB_REPO}/releases/tag/{tag_name}"),
        body: None,
        published_at: None,
        assets,
    }
}

async fn fetch_latest_release_via_redirect() -> Result<GithubRelease, String> {
    let client = build_no_redirect_client()?;
    let resp = client
        .head(GITHUB_LATEST_RELEASE_WEB)
        .send()
        .await
        .map_err(|e| format!("redirect_network_error: {e}"))?;

    if resp.status().is_redirection() {
        if let Some(loc) = resp.headers().get(reqwest::header::LOCATION) {
            if let Ok(loc_str) = loc.to_str() {
                if let Some(tag) = parse_release_tag_from_redirect_url(loc_str) {
                    return Ok(synthesize_release_from_tag(&tag));
                }
            }
        }
    }

    // Fallback: follow redirects with GET in case a proxy strips HEAD Location.
    let get_client = build_http_client()?;
    let get_resp = get_client
        .get(GITHUB_LATEST_RELEASE_WEB)
        .send()
        .await
        .map_err(|e| format!("redirect_get_error: {e}"))?;
    let final_url = get_resp.url().as_str().to_string();
    if let Some(tag) = parse_release_tag_from_redirect_url(&final_url) {
        return Ok(synthesize_release_from_tag(&tag));
    }

    Err(format!("redirect_status_{}", resp.status().as_u16()))
}

async fn fetch_latest_release() -> Result<GithubRelease, String> {
    let client = build_http_client()?;
    let mut last_err = String::new();

    for attempt in 0..CHECK_MAX_ATTEMPTS {
        if attempt > 0 {
            let backoff_ms = 500u64 * (attempt as u64);
            tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
        }
        match client
            .get(GITHUB_LATEST_RELEASE_API)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
        {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    match resp.json::<GithubRelease>().await {
                        Ok(release) => return Ok(release),
                        Err(e) => {
                            last_err = format!("invalid_release_json: {e}");
                        }
                    }
                } else {
                    let code = status.as_u16();
                    last_err = format!("github_api_status_{code}");
                    // 403/429 (API rate limit) or 404 won't succeed on immediate retry;
                    // switch straight to the rate-limit-free web redirect fallback.
                    if code == 403 || code == 429 || code == 404 {
                        break;
                    }
                }
            }
            Err(e) => {
                last_err = format!("network_error: {e}");
            }
        }
    }

    tracing::info!(
        api_error = %last_err,
        "GitHub API release check failed; falling back to web /releases/latest redirect"
    );
    match fetch_latest_release_via_redirect().await {
        Ok(release) => Ok(release),
        Err(fallback_err) => {
            tracing::warn!(
                api_error = %last_err,
                fallback_error = %fallback_err,
                "both GitHub API and web redirect release checks failed"
            );
            Err(last_err)
        }
    }
}

/// Downloads, verifies (SHA-256), and installs the currently available GitHub Release update.
pub async fn install_available_update(
    app: &AppHandle,
    state: &Arc<AppState>,
) -> Result<UpdateStatus, String> {
    // Allow direct retry from `Error` state when we already have a newer release asset URL.
    let mut current = state
        .update_status
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    let has_cached_newer = current.asset_url.is_some()
        && current
            .latest_version
            .as_deref()
            .is_some_and(|v| is_newer_version(v, CURRENT_VERSION));

    if (current.phase != UpdatePhase::Available
        && !(current.phase == UpdatePhase::Error && has_cached_newer))
        || current.asset_url.is_none()
    {
        current = check_for_updates(app, state).await;
    }

    let has_valid_update = current.phase == UpdatePhase::Available
        || (current.phase == UpdatePhase::Error && has_cached_newer);
    if !has_valid_update {
        return Err(current
            .error
            .clone()
            .unwrap_or_else(|| "no_update_available".to_string()));
    }
    let Some(asset_url) = current.asset_url.clone() else {
        return Err("no_matching_platform_asset".to_string());
    };
    let asset_name = current
        .asset_name
        .clone()
        .unwrap_or_else(|| "toprail-update.bin".to_string());

    if state
        .update_in_flight
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Ok(state
            .update_status
            .lock()
            .map(|s| s.clone())
            .unwrap_or(current));
    }

    let run_result = download_verify_and_apply(app, state, &current, &asset_name, &asset_url).await;
    state.update_in_flight.store(false, Ordering::SeqCst);

    match run_result {
        Ok(final_status) => Ok(final_status),
        Err(err) => {
            let err_status = UpdateStatus {
                phase: UpdatePhase::Error,
                error: Some(err.clone()),
                ..current
            };
            set_and_emit_status(app, state, err_status);
            Err(err)
        }
    }
}

async fn download_asset_once(
    client: &reqwest::Client,
    app: &AppHandle,
    state: &Arc<AppState>,
    base: &UpdateStatus,
    part_path: &Path,
    asset_url: &str,
) -> Result<(u64, Option<u64>, String), String> {
    let mut resp = client
        .get(asset_url)
        .send()
        .await
        .map_err(|e| format!("download_request_failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("download_status_{}", resp.status().as_u16()));
    }

    let total_bytes = resp.content_length();
    let mut file = tokio::fs::File::create(part_path)
        .await
        .map_err(|e| format!("create_file_failed: {e}"))?;

    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_percent: Option<u8> = None;

    set_and_emit_status(
        app,
        state,
        UpdateStatus {
            phase: UpdatePhase::Downloading,
            downloaded_bytes: 0,
            total_bytes,
            progress_percent: Some(0),
            error: None,
            ..base.clone()
        },
    );

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("download_stream_failed: {e}"))?
    {
        file.write_all(&chunk)
            .await
            .map_err(|e| format!("write_file_failed: {e}"))?;
        hasher.update(&chunk);
        downloaded = downloaded.saturating_add(chunk.len() as u64);

        let pct = total_bytes
            .filter(|&t| t > 0)
            .map(|t| ((downloaded.saturating_mul(100)) / t).min(100) as u8);
        if pct != last_percent || (total_bytes.is_none() && downloaded % (256 * 1024) == 0) {
            last_percent = pct;
            set_and_emit_status(
                app,
                state,
                UpdateStatus {
                    phase: UpdatePhase::Downloading,
                    downloaded_bytes: downloaded,
                    total_bytes,
                    progress_percent: pct,
                    error: None,
                    ..base.clone()
                },
            );
        }
    }
    file.flush()
        .await
        .map_err(|e| format!("flush_file_failed: {e}"))?;
    drop(file);

    if let Some(expected_len) = total_bytes {
        if downloaded != expected_len {
            let _ = tokio::fs::remove_file(part_path).await;
            return Err(format!(
                "download_truncated: got {downloaded} of {expected_len} bytes"
            ));
        }
    }

    let digest = hasher.finalize();
    let sha256_hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    Ok((downloaded, total_bytes, sha256_hex))
}

async fn download_verify_and_apply(
    app: &AppHandle,
    state: &Arc<AppState>,
    base: &UpdateStatus,
    asset_name: &str,
    asset_url: &str,
) -> Result<UpdateStatus, String> {
    let client = build_download_client()?;

    // Prepare temp download path
    let update_dir = std::env::temp_dir().join("toprail-update");
    tokio::fs::create_dir_all(&update_dir)
        .await
        .map_err(|e| format!("create_temp_dir_failed: {e}"))?;
    let safe_name = Path::new(asset_name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("toprail-update.bin");
    let dest_path = update_dir.join(safe_name);
    let part_path = update_dir.join(format!("{safe_name}.part"));

    let mut download_outcome: Result<(u64, Option<u64>, String), String> =
        Err("download_not_started".to_string());
    for attempt in 0..DOWNLOAD_MAX_ATTEMPTS {
        if attempt > 0 {
            let backoff_ms = 800u64 * (attempt as u64);
            tracing::warn!(
                attempt = attempt + 1,
                asset = %safe_name,
                "retrying update download after transient error"
            );
            tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
        }
        let _ = tokio::fs::remove_file(&part_path).await;
        match download_asset_once(&client, app, state, base, &part_path, asset_url).await {
            Ok(ok) => {
                download_outcome = Ok(ok);
                break;
            }
            Err(err) => {
                let _ = tokio::fs::remove_file(&part_path).await;
                download_outcome = Err(err);
            }
        }
    }

    let (downloaded, total_bytes, actual_sha256) = download_outcome?;
    if dest_path.exists() {
        let _ = tokio::fs::remove_file(&dest_path).await;
    }
    tokio::fs::rename(&part_path, &dest_path)
        .await
        .map_err(|e| format!("finalize_download_failed: {e}"))?;

    // Optional SHA-256 verification against SHA256SUMS.txt (with 2 attempts)
    if let Some(checksum_url) = base.checksum_url.as_deref() {
        set_and_emit_status(
            app,
            state,
            UpdateStatus {
                phase: UpdatePhase::Verifying,
                downloaded_bytes: downloaded,
                total_bytes,
                progress_percent: Some(100),
                error: None,
                ..base.clone()
            },
        );
        for attempt in 0..2 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            if let Ok(sum_resp) = client.get(checksum_url).send().await {
                if sum_resp.status().is_success() {
                    if let Ok(sum_text) = sum_resp.text().await {
                        if let Some(expected) = parse_expected_sha256(&sum_text, safe_name) {
                            if actual_sha256 != expected {
                                let _ = tokio::fs::remove_file(&dest_path).await;
                                return Err("sha256_mismatch".to_string());
                            }
                            tracing::info!(
                                asset = %safe_name,
                                "verified SHA-256 checksum for update"
                            );
                        }
                        break;
                    }
                }
            }
        }
    }

    set_and_emit_status(
        app,
        state,
        UpdateStatus {
            phase: UpdatePhase::Installing,
            downloaded_bytes: downloaded,
            total_bytes,
            progress_percent: Some(100),
            error: None,
            ..base.clone()
        },
    );

    let dest_for_install = dest_path.clone();
    let should_quit =
        tokio::task::spawn_blocking(move || apply_downloaded_installer(&dest_for_install))
            .await
            .map_err(|e| format!("install_task_join_failed: {e}"))??;
    let final_status = UpdateStatus {
        phase: if should_quit {
            UpdatePhase::Installing
        } else {
            UpdatePhase::ReadyToRestart
        },
        downloaded_bytes: downloaded,
        total_bytes,
        progress_percent: Some(100),
        error: None,
        ..base.clone()
    };
    set_and_emit_status(app, state, final_status.clone());

    if should_quit {
        let app_quit = app.clone();
        let state_quit = Arc::clone(state);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(350)).await;
            quit_app_cleanly(&app_quit, &state_quit);
        });
    }

    Ok(final_status)
}

#[cfg(target_os = "macos")]
fn current_macos_app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    for ancestor in exe.ancestors() {
        if ancestor.extension().and_then(|e| e.to_str()) == Some("app") {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn apply_downloaded_installer(dmg_path: &Path) -> Result<bool, String> {
    use std::process::Command;

    let Some(target_app) = current_macos_app_bundle() else {
        // Running via `cargo/tauri dev` (outside a `.app` bundle): open the DMG so the user can inspect/install.
        Command::new("open")
            .arg(dmg_path)
            .spawn()
            .map_err(|e| format!("open_dmg_failed: {e}"))?;
        return Ok(false);
    };

    let pid = std::process::id();
    let mount_point = std::env::temp_dir().join(format!("toprail-dmg-{pid}"));
    let _ = Command::new("hdiutil")
        .args(["detach", "-force"])
        .arg(&mount_point)
        .output();
    let _ = std::fs::create_dir_all(&mount_point);
    // Clear any quarantine flag on the downloaded DMG so hdiutil attaches quickly and cleanly.
    let _ = Command::new("xattr")
        .args(["-d", "com.apple.quarantine"])
        .arg(dmg_path)
        .output();

    let attach = Command::new("hdiutil")
        .args(["attach", "-nobrowse", "-noverify", "-quiet", "-mountpoint"])
        .arg(&mount_point)
        .arg(dmg_path)
        .output()
        .map_err(|e| format!("hdiutil_attach_failed: {e}"))?;
    if !attach.status.success() {
        let stderr = String::from_utf8_lossy(&attach.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            "hdiutil_attach_nonzero".to_string()
        } else {
            format!("hdiutil_attach_failed: {detail}")
        });
    }

    let source_app = std::fs::read_dir(&mount_point)
        .ok()
        .and_then(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().and_then(|e| e.to_str()) == Some("app"))
        })
        .ok_or_else(|| {
            let _ = Command::new("hdiutil")
                .args(["detach", "-force"])
                .arg(&mount_point)
                .status();
            "app_bundle_not_found_in_dmg".to_string()
        })?;

    let script_path = std::env::temp_dir().join(format!("toprail-apply-update-{pid}.sh"));
    let script = r#"#!/bin/sh
PID="$1"
SRC_APP="$2"
DST_APP="$3"
MOUNT_DIR="$4"
DMG_FILE="$5"
SELF_SCRIPT="$6"

i=0
while kill -0 "$PID" 2>/dev/null && [ "$i" -lt 60 ]; do
  sleep 0.25
  i=$((i + 1))
done

STAGE_APP="${DST_APP}.new"
BACKUP_APP="${DST_APP}.old"
rm -rf "$STAGE_APP" "$BACKUP_APP"

if ditto "$SRC_APP" "$STAGE_APP"; then
  if [ -d "$DST_APP" ]; then
    mv "$DST_APP" "$BACKUP_APP" 2>/dev/null || rm -rf "$DST_APP"
  fi
  if mv "$STAGE_APP" "$DST_APP"; then
    rm -rf "$BACKUP_APP"
    xattr -dr com.apple.quarantine "$DST_APP" 2>/dev/null || true
    open -n "$DST_APP"
  else
    [ -d "$BACKUP_APP" ] && mv "$BACKUP_APP" "$DST_APP"
  fi
fi

hdiutil detach -force "$MOUNT_DIR" >/dev/null 2>&1 || true
rmdir "$MOUNT_DIR" 2>/dev/null || true
rm -f "$DMG_FILE" "$SELF_SCRIPT"
"#;
    std::fs::write(&script_path, script)
        .map_err(|e| format!("write_updater_script_failed: {e}"))?;

    Command::new("/bin/sh")
        .arg(&script_path)
        .arg(pid.to_string())
        .arg(&source_app)
        .arg(&target_app)
        .arg(&mount_point)
        .arg(dmg_path)
        .arg(&script_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("spawn_updater_script_failed: {e}"))?;

    Ok(true)
}

#[cfg(target_os = "windows")]
fn apply_downloaded_installer(installer_path: &Path) -> Result<bool, String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let lower = installer_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if lower.ends_with(".exe") || lower.ends_with(".msi") {
        // Spawn a detached PowerShell updater that waits for Toprail.exe to release file locks,
        // launches the installer via ShellExecute (`Start-Process`, handling UAC cleanly instead
        // of failing with OS error 740), and automatically relaunches Toprail after upgrade.
        let pid = std::process::id();
        let current_exe = std::env::current_exe()
            .ok()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let script_path = std::env::temp_dir().join(format!("toprail-apply-update-{pid}.ps1"));
        let is_msi = lower.ends_with(".msi");
        let script = r#"param(
  [int]$OldPid,
  [string]$Installer,
  [string]$AppExe,
  [string]$IsMsi,
  [string]$SelfScript
)

for ($i = 0; $i -lt 80; $i++) {
  if (-not (Get-Process -Id $OldPid -ErrorAction SilentlyContinue)) { break }
  Start-Sleep -Milliseconds 250
}
Start-Sleep -Milliseconds 400

try {
  if ($IsMsi -eq '1') {
    $proc = Start-Process -FilePath 'msiexec.exe' -ArgumentList @('/i', $Installer, '/passive') -Wait -PassThru
  } else {
    $proc = Start-Process -FilePath $Installer -ArgumentList '/S' -Wait -PassThru
    if ($proc -and $proc.ExitCode -ne 0) {
      Start-Process -FilePath $Installer -Wait
    }
  }
} catch {
  try { Start-Process -FilePath $Installer -Wait } catch {}
}

$candidates = @()
if ($AppExe) { $candidates += $AppExe }
if ($env:LOCALAPPDATA) { $candidates += (Join-Path $env:LOCALAPPDATA 'Toprail\Toprail.exe') }
if ($env:ProgramFiles) { $candidates += (Join-Path $env:ProgramFiles 'Toprail\Toprail.exe') }

foreach ($exe in $candidates) {
  if ($exe -and (Test-Path -LiteralPath $exe)) {
    Start-Process -FilePath $exe
    break
  }
}

Remove-Item -LiteralPath $Installer -Force -ErrorAction SilentlyContinue
Remove-Item -LiteralPath $SelfScript -Force -ErrorAction SilentlyContinue
"#;
        std::fs::write(&script_path, script)
            .map_err(|e| format!("write_updater_script_failed: {e}"))?;

        Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
            ])
            .arg(&script_path)
            .arg(pid.to_string())
            .arg(installer_path)
            .arg(&current_exe)
            .arg(if is_msi { "1" } else { "0" })
            .arg(&script_path)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("spawn_updater_script_failed: {e}"))?;
        Ok(true)
    } else {
        Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(installer_path)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("open_installer_failed: {e}"))?;
        Ok(false)
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn apply_downloaded_installer(installer_path: &Path) -> Result<bool, String> {
    let _ = std::process::Command::new("xdg-open")
        .arg(installer_path)
        .spawn();
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_v_prefix_and_prerelease() {
        assert!(is_newer_version("v1.1.0", "1.0.0"));
        assert!(is_newer_version("1.0.1", "1.0.0"));
        assert!(is_newer_version("2.0.0", "1.9.9"));
        assert!(is_newer_version("1.0.0", "1.0.0-rc.1"));
        assert!(!is_newer_version("v1.0.0", "1.0.0"));
        assert!(!is_newer_version("0.9.9", "1.0.0"));
        assert!(!is_newer_version("1.0.0-beta.1", "1.0.0"));
    }

    #[test]
    fn platform_asset_matcher_picks_expected_artifacts() {
        let assets = vec![
            GithubAsset {
                name: "Toprail_1.1.0_aarch64.dmg".into(),
                browser_download_url: "https://example.com/mac.dmg".into(),
            },
            GithubAsset {
                name: "Toprail_1.1.0_x64-setup.exe".into(),
                browser_download_url: "https://example.com/win.exe".into(),
            },
            GithubAsset {
                name: "SHA256SUMS.txt".into(),
                browser_download_url: "https://example.com/sums.txt".into(),
            },
        ];

        assert_eq!(
            select_asset_for_target(&assets, "macos", "aarch64").map(|a| a.name.as_str()),
            Some("Toprail_1.1.0_aarch64.dmg")
        );
        assert_eq!(
            select_asset_for_target(&assets, "windows", "x86_64").map(|a| a.name.as_str()),
            Some("Toprail_1.1.0_x64-setup.exe")
        );
        assert_eq!(
            find_checksum_asset(&assets).map(|a| a.name.as_str()),
            Some("SHA256SUMS.txt")
        );
    }

    #[test]
    fn sha256sums_parser_matches_exact_filename() {
        let hash = "a".repeat(64);
        let sums = format!("{hash}  dist-release/Toprail_1.1.0_aarch64.dmg\n");
        assert_eq!(
            parse_expected_sha256(&sums, "Toprail_1.1.0_aarch64.dmg"),
            Some(hash)
        );
        assert_eq!(parse_expected_sha256(&sums, "other.dmg"), None);
    }

    #[test]
    fn redirect_url_parser_and_synthesized_release_cover_all_platforms() {
        assert_eq!(
            parse_release_tag_from_redirect_url(
                "https://github.com/CuO-kokomi/toprail/releases/tag/v1.2.0"
            ),
            Some("v1.2.0".to_string())
        );
        assert_eq!(
            parse_release_tag_from_redirect_url("/CuO-kokomi/toprail/releases/tag/v1.2.1?foo=1"),
            Some("v1.2.1".to_string())
        );
        assert_eq!(
            parse_release_tag_from_redirect_url("https://github.com/CuO-kokomi/toprail/releases"),
            None
        );

        let release = synthesize_release_from_tag("v1.2.0");
        assert_eq!(release.tag_name, "v1.2.0");
        assert_eq!(
            select_asset_for_target(&release.assets, "macos", "aarch64").map(|a| a.name.as_str()),
            Some("Toprail_1.2.0_aarch64.dmg")
        );
        assert_eq!(
            select_asset_for_target(&release.assets, "windows", "x86_64").map(|a| a.name.as_str()),
            Some("Toprail_1.2.0_x64-setup.exe")
        );
        assert_eq!(
            select_asset_for_target(&release.assets, "linux", "x86_64").map(|a| a.name.as_str()),
            Some("Toprail_1.2.0_amd64.AppImage")
        );
        assert_eq!(
            select_asset_for_target(&release.assets, "linux", "aarch64").map(|a| a.name.as_str()),
            Some("Toprail_1.2.0_arm64.deb")
        );
        assert_eq!(
            find_checksum_asset(&release.assets).map(|a| a.name.as_str()),
            Some("SHA256SUMS.txt")
        );
    }

    #[tokio::test]
    #[ignore = "live network check against GitHub Releases (api + redirect + download + sha256)"]
    async fn live_github_release_api_redirect_and_sha256_smoke() {
        let api_release = fetch_latest_release()
            .await
            .expect("fetch_latest_release via API or fallback");
        eprintln!(
            "API/fallback latest release: tag={} assets={}",
            api_release.tag_name,
            api_release.assets.len()
        );
        assert!(parse_semver(&api_release.tag_name).is_some());

        let redirect_release = fetch_latest_release_via_redirect()
            .await
            .expect("fetch_latest_release_via_redirect");
        eprintln!(
            "Redirect latest release: tag={} assets={}",
            redirect_release.tag_name,
            redirect_release.assets.len()
        );
        assert_eq!(redirect_release.tag_name, api_release.tag_name);

        let asset = select_platform_asset(&api_release.assets).expect("platform asset");
        let sums = find_checksum_asset(&api_release.assets).expect("SHA256SUMS.txt");
        let client = build_download_client().expect("download client");

        let sums_text = client
            .get(&sums.browser_download_url)
            .send()
            .await
            .expect("fetch SHA256SUMS.txt")
            .text()
            .await
            .expect("read SHA256SUMS.txt");
        let expected_sha = parse_expected_sha256(&sums_text, &asset.name)
            .expect("expected sha256 entry for platform asset");

        let mut resp = client
            .get(&asset.browser_download_url)
            .send()
            .await
            .expect("download platform asset");
        assert!(resp.status().is_success(), "status={}", resp.status());
        let expected_len = resp.content_length();
        let mut hasher = Sha256::new();
        let mut total = 0u64;
        while let Some(chunk) = resp.chunk().await.expect("read chunk") {
            hasher.update(&chunk);
            total += chunk.len() as u64;
        }
        if let Some(len) = expected_len {
            assert_eq!(total, len, "downloaded byte count mismatch");
        }
        let actual_sha: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        eprintln!(
            "Downloaded {} ({} bytes), sha256={} (verified!)",
            asset.name, total, actual_sha
        );
        assert_eq!(actual_sha, expected_sha);
    }
}
