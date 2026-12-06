use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use toprail_core::{ClipboardItem, ClipboardState, ScrubDecision, SecretRuleKind, SecretScrubber};
use uuid::Uuid;

/// Default maximum in-memory ring-buffer capacity.
pub const DEFAULT_MAX_CLIPBOARD_ITEMS: usize = 30;

/// Default password managers & credential vaults excluded from opt-in clipboard capture.
pub const DEFAULT_EXCLUDED_APPS: &[&str] = &[
    "1Password",
    "Bitwarden",
    "KeePassXC",
    "Passwords",
    "Keychain Access",
    "Dashlane",
    "LastPass",
    "com.1password.1password",
    "com.bitwarden.desktop",
    "org.keepassxc.keepassxc",
    "com.apple.Passwords",
    "com.apple.keychainaccess",
    "com.dashlane.dashlanephonefinal",
    "com.lastpass.LastPass",
];

/// OS-level clipboard concealment metadata supplied alongside newly copied text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ClipboardMetadata {
    pub is_concealed: bool,
    pub is_transient: bool,
    pub source_app: Option<String>,
}

/// Structured outcome describing why an incoming clipboard observation was stored or ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ClipboardIngestOutcome {
    Stored,
    PromotedDuplicate,
    IgnoredDisabled,
    IgnoredPaused,
    IgnoredEmpty,
    IgnoredDuplicateTop,
    SkippedSecret { rule: SecretRuleKind },
}

impl ClipboardIngestOutcome {
    pub fn was_recorded(self) -> bool {
        matches!(self, Self::Stored | Self::PromotedDuplicate)
    }
}

/// Opt-in, privacy-guarded, memory-only clipboard ring buffer.
///
/// Always starts **disabled** (`enabled == false`) until explicitly toggled on by the user.
/// Never writes clipboard entries to disk.
pub struct ClipboardWidgetService {
    state: ClipboardState,
    scrubber: SecretScrubber,
    max_items: usize,
    ttl: Option<Duration>,
    excluded_apps: Vec<String>,
}

impl Default for ClipboardWidgetService {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_CLIPBOARD_ITEMS)
    }
}

impl ClipboardWidgetService {
    pub fn new(max_items: usize) -> Self {
        Self {
            state: ClipboardState::default(), // enabled == false by default
            scrubber: SecretScrubber::new(),
            max_items: max_items.max(1),
            ttl: None,
            excluded_apps: DEFAULT_EXCLUDED_APPS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        }
    }

    pub fn state(&self) -> &ClipboardState {
        &self.state
    }

    pub fn max_items(&self) -> usize {
        self.max_items
    }

    pub fn ttl(&self) -> Option<Duration> {
        self.ttl
    }

    /// Sets an optional in-memory TTL after which unpinned clipboard items are expired.
    pub fn set_ttl(&mut self, ttl: Option<Duration>) {
        self.ttl = ttl;
        self.purge_expired();
    }

    pub fn excluded_apps(&self) -> &[String] {
        &self.excluded_apps
    }

    pub fn set_excluded_apps(&mut self, apps: Vec<String>) {
        self.excluded_apps = apps
            .into_iter()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty())
            .collect();
    }

    pub fn add_excluded_app(&mut self, app: impl Into<String>) {
        let name = app.into().trim().to_string();
        if !name.is_empty()
            && !self
                .excluded_apps
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&name))
        {
            self.excluded_apps.push(name);
        }
    }

    /// Total count of concealed, excluded-app, or secret-scrubbed entries dropped.
    pub fn scrubbed_count(&self) -> u64 {
        self.state.skipped_secret_count
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.state.enabled = enabled;
        if !enabled {
            self.clear_unpinned();
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.state.paused = paused;
    }

    /// Backwards-compatible ingest helper accepting a boolean OS concealment flag.
    pub fn ingest(&mut self, text: String, os_concealed: bool) -> bool {
        let meta = ClipboardMetadata {
            is_concealed: os_concealed,
            is_transient: false,
            source_app: None,
        };
        self.ingest_with_metadata(text, &meta).was_recorded()
    }

    /// Ingests newly observed clipboard text using full OS concealment & frontmost-app metadata.
    pub fn ingest_with_metadata(
        &mut self,
        text: String,
        meta: &ClipboardMetadata,
    ) -> ClipboardIngestOutcome {
        self.ingest_at(text, meta, Utc::now())
    }

    /// Observes a clipboard change using OS concealment metadata BEFORE text is even read.
    /// When `meta` marks the pasteboard as concealed, transient, or from an excluded password
    /// manager, `text` may be `None` so secret bytes are never read while still incrementing the
    /// scrubbed counter.
    pub fn observe_with_metadata(
        &mut self,
        text: Option<String>,
        meta: &ClipboardMetadata,
    ) -> ClipboardIngestOutcome {
        let now = Utc::now();
        self.purge_expired_at(now);

        if !self.state.enabled {
            return ClipboardIngestOutcome::IgnoredDisabled;
        }
        if self.state.paused {
            return ClipboardIngestOutcome::IgnoredPaused;
        }
        if meta.is_concealed || meta.is_transient {
            self.record_skip(SecretRuleKind::OsConcealedMarker);
            return ClipboardIngestOutcome::SkippedSecret {
                rule: SecretRuleKind::OsConcealedMarker,
            };
        }
        if let Some(app) = meta.source_app.as_deref() {
            if self.is_excluded_app(app) {
                self.record_skip(SecretRuleKind::ExcludedApp);
                return ClipboardIngestOutcome::SkippedSecret {
                    rule: SecretRuleKind::ExcludedApp,
                };
            }
        }
        let Some(text) = text else {
            return ClipboardIngestOutcome::IgnoredEmpty;
        };
        self.ingest_at(text, meta, now)
    }

    /// Deterministic timestamp variant of [`Self::ingest_with_metadata`] for TTL expiry tests.
    pub fn ingest_at(
        &mut self,
        text: String,
        meta: &ClipboardMetadata,
        now: DateTime<Utc>,
    ) -> ClipboardIngestOutcome {
        self.purge_expired_at(now);

        if !self.state.enabled {
            return ClipboardIngestOutcome::IgnoredDisabled;
        }
        if self.state.paused {
            return ClipboardIngestOutcome::IgnoredPaused;
        }
        if text.trim().is_empty() {
            return ClipboardIngestOutcome::IgnoredEmpty;
        }

        // 1. OS password-manager concealment / transient flags.
        if meta.is_concealed || meta.is_transient {
            self.record_skip(SecretRuleKind::OsConcealedMarker);
            return ClipboardIngestOutcome::SkippedSecret {
                rule: SecretRuleKind::OsConcealedMarker,
            };
        }

        // 2. Frontmost excluded app check (1Password, Bitwarden, KeePassXC, etc.).
        if let Some(app) = meta.source_app.as_deref() {
            if self.is_excluded_app(app) {
                self.record_skip(SecretRuleKind::ExcludedApp);
                return ClipboardIngestOutcome::SkippedSecret {
                    rule: SecretRuleKind::ExcludedApp,
                };
            }
        }

        // 3. Defense-in-depth regex secret scrubber (API keys, PEM keys, JWTs, Bearer tokens).
        if let ScrubDecision::DropSecret { rule } = self.scrubber.inspect(&text) {
            self.record_skip(rule);
            return ClipboardIngestOutcome::SkippedSecret { rule };
        }

        // 4. Deduplicate: no-op if already at index 0; promote existing entry if older.
        if let Some(pos) = self.state.items.iter().position(|item| item.text == text) {
            if pos == 0 {
                return ClipboardIngestOutcome::IgnoredDuplicateTop;
            }
            let mut existing = self.state.items.remove(pos);
            existing.copied_at = now;
            self.state.items.insert(0, existing);
            return ClipboardIngestOutcome::PromotedDuplicate;
        }

        let preview = build_preview(&text);
        let item = ClipboardItem {
            id: Uuid::new_v4().to_string(),
            char_count: text.chars().count(),
            preview,
            text,
            pinned: false,
            copied_at: now,
        };
        self.state.items.insert(0, item);
        self.trim();
        ClipboardIngestOutcome::Stored
    }

    /// Toggles pin state on an item by ID; returns `Some(new_pinned_state)` if found.
    pub fn toggle_pin(&mut self, id: &str) -> Option<bool> {
        let item = self.state.items.iter_mut().find(|i| i.id == id)?;
        item.pinned = !item.pinned;
        Some(item.pinned)
    }

    /// Sets pin state explicitly on an item by ID.
    pub fn set_pinned(&mut self, id: &str, pinned: bool) -> bool {
        if let Some(item) = self.state.items.iter_mut().find(|i| i.id == id) {
            item.pinned = pinned;
            true
        } else {
            false
        }
    }

    /// Case-insensitive substring search over stored items (pinned + unpinned).
    pub fn search(&self, query: &str) -> Vec<&ClipboardItem> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.state.items.iter().collect();
        }
        self.state
            .items
            .iter()
            .filter(|item| item.text.to_ascii_lowercase().contains(&q))
            .collect()
    }

    /// Removes a single item by ID (works for both pinned and unpinned items).
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.state.items.len();
        self.state.items.retain(|i| i.id != id);
        self.state.items.len() != before
    }

    /// Clears every entry including pinned items.
    pub fn clear_all(&mut self) {
        self.state.items.clear();
    }

    /// Clears only unpinned entries, retaining pinned items.
    pub fn clear_unpinned(&mut self) {
        self.state.items.retain(|i| i.pinned);
    }

    /// Expires unpinned items older than the configured TTL relative to `Utc::now()`.
    pub fn purge_expired(&mut self) -> usize {
        self.purge_expired_at(Utc::now())
    }

    /// Deterministic TTL expiration relative to `now`. Pinned items never expire.
    pub fn purge_expired_at(&mut self, now: DateTime<Utc>) -> usize {
        let Some(ttl) = self.ttl else {
            return 0;
        };
        let Ok(ttl_chrono) = chrono::Duration::from_std(ttl) else {
            return 0;
        };
        let before = self.state.items.len();
        self.state
            .items
            .retain(|item| item.pinned || now.signed_duration_since(item.copied_at) <= ttl_chrono);
        before.saturating_sub(self.state.items.len())
    }

    /// Returns `true` if `source_app` matches any excluded password manager name or bundle ID.
    pub fn is_excluded_app(&self, source_app: &str) -> bool {
        let candidate = source_app.trim().to_ascii_lowercase();
        if candidate.is_empty() {
            return false;
        }
        self.excluded_apps.iter().any(|excluded| {
            let ex = excluded.to_ascii_lowercase();
            candidate == ex || candidate.contains(&ex)
        })
    }

    fn record_skip(&mut self, rule: SecretRuleKind) {
        self.state.skipped_secret_count = self.state.skipped_secret_count.saturating_add(1);
        self.state.last_skipped_rule = Some(rule);
    }

    fn trim(&mut self) {
        while self.state.items.len() > self.max_items {
            if let Some(pos) = self.state.items.iter().rposition(|i| !i.pinned) {
                self.state.items.remove(pos);
            } else {
                break;
            }
        }
    }
}

fn build_preview(text: &str) -> String {
    text.lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim()
        .chars()
        .take(80)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_by_default_and_ignores_copies_until_opted_in() {
        let mut clip = ClipboardWidgetService::default();
        assert!(!clip.state().enabled);
        assert_eq!(clip.max_items(), 30);

        let res = clip.ingest_with_metadata("hello world".into(), &ClipboardMetadata::default());
        assert_eq!(res, ClipboardIngestOutcome::IgnoredDisabled);
        assert!(clip.state().items.is_empty());

        clip.set_enabled(true);
        let res = clip.ingest_with_metadata("hello world".into(), &ClipboardMetadata::default());
        assert_eq!(res, ClipboardIngestOutcome::Stored);
        assert_eq!(clip.state().items.len(), 1);
    }

    #[test]
    fn skips_concealed_transient_and_password_manager_apps() {
        let mut clip = ClipboardWidgetService::default();
        clip.set_enabled(true);

        // Concealed flag
        assert_eq!(
            clip.ingest_with_metadata(
                "hunter2".into(),
                &ClipboardMetadata {
                    is_concealed: true,
                    is_transient: false,
                    source_app: None,
                },
            ),
            ClipboardIngestOutcome::SkippedSecret {
                rule: SecretRuleKind::OsConcealedMarker,
            }
        );

        // Transient flag
        assert_eq!(
            clip.ingest_with_metadata(
                "temp-paste".into(),
                &ClipboardMetadata {
                    is_concealed: false,
                    is_transient: true,
                    source_app: None,
                },
            ),
            ClipboardIngestOutcome::SkippedSecret {
                rule: SecretRuleKind::OsConcealedMarker,
            }
        );

        // Excluded password managers
        for app in [
            "1Password",
            "Bitwarden",
            "KeePassXC",
            "Passwords",
            "Keychain Access",
            "Dashlane",
            "LastPass",
            "com.bitwarden.desktop",
        ] {
            assert_eq!(
                clip.ingest_with_metadata(
                    "regular-looking-passphrase".into(),
                    &ClipboardMetadata {
                        is_concealed: false,
                        is_transient: false,
                        source_app: Some(app.into()),
                    },
                ),
                ClipboardIngestOutcome::SkippedSecret {
                    rule: SecretRuleKind::ExcludedApp,
                },
                "expected app '{app}' to be excluded"
            );
        }

        assert!(clip.state().items.is_empty());
        assert_eq!(clip.scrubbed_count(), 10);
    }

    #[test]
    fn scrubs_api_keys_pem_jwts_and_bearer_tokens() {
        let mut clip = ClipboardWidgetService::default();
        clip.set_enabled(true);
        let meta = ClipboardMetadata::default();

        let secrets = [
            (
                "sk-proj-abcdefghijklmnopqrstuvwxyz0123456789",
                SecretRuleKind::OpenAiOrAnthropicKey,
            ),
            (
                "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
                SecretRuleKind::GitHubToken,
            ),
            ("AKIAIOSFODNN7EXAMPLE", SecretRuleKind::AwsAccessKey),
            (
                "-----BEGIN RSA PRIVATE KEY-----\nMIIEpAIBAAKCAQEA",
                SecretRuleKind::PrivateKeyPem,
            ),
            (
                "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
                SecretRuleKind::JwtToken,
            ),
            (
                "Authorization: Bearer abcdefghijklmnopqrstuvwxyz0123456789",
                SecretRuleKind::BearerToken,
            ),
        ];

        for (secret, expected_rule) in secrets {
            assert_eq!(
                clip.ingest_with_metadata(secret.into(), &meta),
                ClipboardIngestOutcome::SkippedSecret {
                    rule: expected_rule,
                }
            );
        }

        assert!(clip.state().items.is_empty());
        assert_eq!(clip.scrubbed_count(), 6);
        assert_eq!(
            clip.state().last_skipped_rule,
            Some(SecretRuleKind::BearerToken)
        );
    }

    #[test]
    fn ring_buffer_pin_pause_search_remove_and_ttl() {
        let mut clip = ClipboardWidgetService::new(3);
        clip.set_enabled(true);
        let meta = ClipboardMetadata::default();
        let t0 = Utc::now();

        clip.ingest_at("first item".into(), &meta, t0);
        let first_id = clip.state().items[0].id.clone();
        assert_eq!(clip.toggle_pin(&first_id), Some(true));

        // Pause prevents ingestion.
        clip.set_paused(true);
        assert_eq!(
            clip.ingest_at("while paused".into(), &meta, t0),
            ClipboardIngestOutcome::IgnoredPaused
        );
        clip.set_paused(false);

        // Fill past max_items=3 -> oldest unpinned evicted, pinned item preserved!
        clip.ingest_at(
            "second item".into(),
            &meta,
            t0 + chrono::Duration::seconds(10),
        );
        clip.ingest_at(
            "third item".into(),
            &meta,
            t0 + chrono::Duration::seconds(20),
        );
        clip.ingest_at(
            "fourth rust item".into(),
            &meta,
            t0 + chrono::Duration::seconds(30),
        );

        assert_eq!(clip.state().items.len(), 3);
        assert!(clip
            .state()
            .items
            .iter()
            .any(|i| i.id == first_id && i.pinned));
        assert!(!clip.state().items.iter().any(|i| i.text == "second item"));

        // Search is case-insensitive.
        let hits = clip.search("RUST");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].text, "fourth rust item");

        // TTL expiry removes unpinned old items while preserving pinned items.
        clip.set_ttl(Some(Duration::from_secs(60)));
        let expired = clip.purge_expired_at(t0 + chrono::Duration::seconds(120));
        assert_eq!(expired, 2);
        assert_eq!(clip.state().items.len(), 1);
        assert_eq!(clip.state().items[0].id, first_id);

        // Explicit remove & clear_all work on pinned items too.
        assert!(clip.remove(&first_id));
        assert!(clip.state().items.is_empty());

        clip.ingest_at("final".into(), &meta, t0 + chrono::Duration::seconds(130));
        clip.clear_all();
        assert!(clip.state().items.is_empty());
    }

    #[test]
    fn observe_with_metadata_skips_concealed_without_reading_text_and_ingests_normal() {
        let mut clip = ClipboardWidgetService::default();
        clip.set_enabled(true);

        // Concealed pasteboard: text is None (never read from OS), counter still increments.
        let concealed_res = clip.observe_with_metadata(
            None,
            &ClipboardMetadata {
                is_concealed: true,
                is_transient: false,
                source_app: Some("com.apple.Terminal".into()),
            },
        );
        assert_eq!(
            concealed_res,
            ClipboardIngestOutcome::SkippedSecret {
                rule: SecretRuleKind::OsConcealedMarker,
            }
        );
        assert_eq!(clip.scrubbed_count(), 1);
        assert!(clip.state().items.is_empty());

        // Excluded password manager: text is None (never read from OS).
        let excluded_res = clip.observe_with_metadata(
            None,
            &ClipboardMetadata {
                is_concealed: false,
                is_transient: false,
                source_app: Some("com.1password.1password".into()),
            },
        );
        assert_eq!(
            excluded_res,
            ClipboardIngestOutcome::SkippedSecret {
                rule: SecretRuleKind::ExcludedApp,
            }
        );
        assert_eq!(clip.scrubbed_count(), 2);

        // Normal text is ingested cleanly.
        let normal_res = clip.observe_with_metadata(
            Some("cargo test --workspace".into()),
            &ClipboardMetadata {
                is_concealed: false,
                is_transient: false,
                source_app: Some("com.apple.Terminal".into()),
            },
        );
        assert_eq!(normal_res, ClipboardIngestOutcome::Stored);
        assert_eq!(clip.state().items.len(), 1);
        assert_eq!(clip.state().items[0].text, "cargo test --workspace");
    }
}
