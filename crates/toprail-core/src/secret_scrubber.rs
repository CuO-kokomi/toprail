use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// Category of sensitive secret detected by [`SecretScrubber`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretRuleKind {
    OsConcealedMarker,
    ExcludedApp,
    OpenAiOrAnthropicKey,
    GitHubToken,
    AwsAccessKey,
    PrivateKeyPem,
    JwtToken,
    BearerToken,
    GenericHighEntropySecret,
}

/// Finer-grained classification used internally and for diagnostics/auditing while preserving
/// wire-stable [`SecretRuleKind`] variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetailedSecretKind {
    OpenAiKey,
    AnthropicKey,
    GitHubToken,
    AwsAccessKey,
    GoogleApiKey,
    GoogleOAuthSecret,
    SlackToken,
    PrivateKeyPem,
    JwtToken,
    BearerToken,
    HighEntropyAssignment,
    HighEntropyToken,
}

/// Decision returned when evaluating clipboard or log content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ScrubDecision {
    Allow,
    DropSecret { rule: SecretRuleKind },
}

/// Defense-in-depth secret detector & scrubber for the opt-in Clipboard widget,
/// hook arguments, and log pipelines.
pub struct SecretScrubber {
    rules: Vec<(SecretRuleKind, DetailedSecretKind, Regex)>,
    assignment_re: Regex,
}

impl Default for SecretScrubber {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretScrubber {
    /// Returns a process-wide cached [`SecretScrubber`] instance so hot paths
    /// never recompile regex rules repeatedly.
    pub fn global() -> &'static Self {
        static GLOBAL: OnceLock<SecretScrubber> = OnceLock::new();
        GLOBAL.get_or_init(Self::new)
    }

    pub fn new() -> Self {
        let patterns: &[(SecretRuleKind, DetailedSecretKind, &str)] = &[
            (
                SecretRuleKind::PrivateKeyPem,
                DetailedSecretKind::PrivateKeyPem,
                r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----",
            ),
            (
                SecretRuleKind::OpenAiOrAnthropicKey,
                DetailedSecretKind::AnthropicKey,
                r"\bsk-ant-[A-Za-z0-9_\-]{20,}\b",
            ),
            (
                SecretRuleKind::OpenAiOrAnthropicKey,
                DetailedSecretKind::OpenAiKey,
                r"\bsk-(?:proj-|svcacct-|live-|test-)?[A-Za-z0-9_\-]{20,}\b",
            ),
            (
                SecretRuleKind::GitHubToken,
                DetailedSecretKind::GitHubToken,
                r"\b(?:ghp|gho|ghu|ghs|ghr|github_pat)_[A-Za-z0-9_]{20,}\b",
            ),
            (
                SecretRuleKind::AwsAccessKey,
                DetailedSecretKind::AwsAccessKey,
                r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b",
            ),
            (
                SecretRuleKind::GenericHighEntropySecret,
                DetailedSecretKind::GoogleApiKey,
                r"\bAIza[0-9A-Za-z_\-]{35}\b",
            ),
            (
                SecretRuleKind::GenericHighEntropySecret,
                DetailedSecretKind::GoogleOAuthSecret,
                r"\bGOCSPX-[0-9A-Za-z_\-]{20,}\b",
            ),
            (
                SecretRuleKind::GenericHighEntropySecret,
                DetailedSecretKind::SlackToken,
                r"\b(?:xox[baprs]-[0-9A-Za-z\-]{10,}|xapp-[0-9]-[A-Za-z0-9\-]{10,})\b",
            ),
            (
                SecretRuleKind::JwtToken,
                DetailedSecretKind::JwtToken,
                r"\beyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}\b",
            ),
            (
                SecretRuleKind::BearerToken,
                DetailedSecretKind::BearerToken,
                r"(?i)\bBearer\s+[A-Za-z0-9\-._~+/]{20,}=*",
            ),
        ];

        let rules = patterns
            .iter()
            .filter_map(|(rule, detail, pat)| Regex::new(pat).ok().map(|re| (*rule, *detail, re)))
            .collect();

        // Matches sensitive key=value or key: value assignments (e.g., `.env` or shell exports).
        let assignment_re = Regex::new(
            r#"(?i)\b[A-Z0-9_]*(?:API_?KEY|SECRET|TOKEN|PASSWORD|PASSWD|PRIVATE_?KEY|ACCESS_?KEY|CLIENT_?SECRET|AUTH_?KEY)\b\s*[:=]\s*['"]?([^\s'"`#;]{12,})['"]?"#,
        )
        .expect("static assignment regex must compile");

        Self {
            rules,
            assignment_re,
        }
    }

    /// Inspects text and returns [`ScrubDecision::DropSecret`] if any known credential pattern
    /// or high-entropy secret line is detected.
    pub fn inspect(&self, text: &str) -> ScrubDecision {
        if let Some((rule, _)) = self.inspect_detailed(text) {
            ScrubDecision::DropSecret { rule }
        } else {
            ScrubDecision::Allow
        }
    }

    /// Returns both the wire-safe [`SecretRuleKind`] and the finer [`DetailedSecretKind`].
    pub fn inspect_detailed(&self, text: &str) -> Option<(SecretRuleKind, DetailedSecretKind)> {
        for (rule, detail, re) in &self.rules {
            if re.is_match(text) {
                return Some((*rule, *detail));
            }
        }

        // Check `SECRET=...` / `API_KEY: ...` lines with sufficient randomness.
        for caps in self.assignment_re.captures_iter(text) {
            if let Some(val) = caps.get(1) {
                let candidate = val.as_str();
                if is_likely_secret_assignment_value(candidate) {
                    return Some((
                        SecretRuleKind::GenericHighEntropySecret,
                        DetailedSecretKind::HighEntropyAssignment,
                    ));
                }
            }
        }

        // Check standalone high-entropy secret lines (e.g. a developer copied a raw API secret).
        for line in text.lines() {
            let trimmed = line
                .trim()
                .trim_matches(|c| c == '"' || c == '\'' || c == '`');
            if is_standalone_high_entropy_secret(trimmed) {
                return Some((
                    SecretRuleKind::GenericHighEntropySecret,
                    DetailedSecretKind::HighEntropyToken,
                ));
            }
        }

        None
    }

    /// Replaces matched secrets inside `text` with `[REDACTED]` so command previews and logs
    /// remain informative without leaking credentials.
    pub fn redact(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (_, _, re) in &self.rules {
            out = re.replace_all(&out, "[REDACTED]").into_owned();
        }
        out = self
            .assignment_re
            .replace_all(&out, |caps: &regex::Captures<'_>| {
                let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
                let val = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                if is_likely_secret_assignment_value(val) {
                    full.replacen(val, "[REDACTED]", 1)
                } else {
                    full.to_string()
                }
            })
            .into_owned();
        out
    }
}

/// Computes Shannon entropy in bits per byte for `s`.
pub fn shannon_entropy(s: &str) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    let mut freq = [0usize; 256];
    let bytes = s.as_bytes();
    for &b in bytes {
        freq[b as usize] += 1;
    }
    let len = bytes.len() as f64;
    let mut entropy = 0.0;
    for &count in &freq {
        if count > 0 {
            let p = count as f64 / len;
            entropy -= p * p.log2();
        }
    }
    entropy
}

fn char_class_diversity(s: &str) -> u8 {
    let mut has_upper = false;
    let mut has_lower = false;
    let mut has_digit = false;
    let mut has_symbol = false;
    for c in s.chars() {
        if c.is_ascii_uppercase() {
            has_upper = true;
        } else if c.is_ascii_lowercase() {
            has_lower = true;
        } else if c.is_ascii_digit() {
            has_digit = true;
        } else if !c.is_whitespace() {
            has_symbol = true;
        }
    }
    (has_upper as u8) + (has_lower as u8) + (has_digit as u8) + (has_symbol as u8)
}

fn looks_like_placeholder(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.contains("example")
        || lower.contains("placeholder")
        || lower.contains("changeme")
        || lower.contains("your_")
        || lower.contains("dummy")
        || lower.starts_with("${")
        || lower.starts_with("$")
        || lower.starts_with('<')
        || lower == "redacted"
        || lower == "[redacted]"
}

fn is_uuid(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() == 36
        && bytes[8] == b'-'
        && bytes[13] == b'-'
        && bytes[18] == b'-'
        && bytes[23] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| matches!(i, 8 | 13 | 18 | 23) || b.is_ascii_hexdigit())
}

fn is_likely_secret_assignment_value(val: &str) -> bool {
    if val.len() < 12 || looks_like_placeholder(val) {
        return false;
    }
    if val.starts_with("http://") || val.starts_with("https://") || val.starts_with('/') {
        return false;
    }
    let entropy = shannon_entropy(val);
    let classes = char_class_diversity(val);
    (entropy >= 3.4 && classes >= 2) || (val.len() >= 24 && entropy >= 3.2)
}

fn is_standalone_high_entropy_secret(line: &str) -> bool {
    // Must be a single whitespace-free token of 28..=256 ASCII printable chars.
    if line.len() < 28 || line.len() > 256 {
        return false;
    }
    if line
        .bytes()
        .any(|b| b.is_ascii_whitespace() || !b.is_ascii_graphic())
    {
        return false;
    }
    // Exclude URLs, file paths, UUIDs, pure hex SHAs (git commits), and obvious identifiers.
    if line.contains("://")
        || line.starts_with('/')
        || line.starts_with("./")
        || line.starts_with("~/")
        || line.contains('\\')
        || is_uuid(line)
        || looks_like_placeholder(line)
    {
        return false;
    }
    // Pure lowercase hex of length 40 or 64 is typically a git commit or SHA-256 checksum.
    if (line.len() == 40 || line.len() == 64)
        && line.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return false;
    }
    // Multi-segment file/module paths with slashes.
    if line.matches('/').count() >= 2 {
        return false;
    }

    let classes = char_class_diversity(line);
    let entropy = shannon_entropy(line);
    classes >= 3 && entropy >= 4.2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_all_major_provider_secrets_and_keys() {
        let s = SecretScrubber::new();

        // OpenAI & Anthropic
        assert_eq!(
            s.inspect("sk-proj-abcdefghijklmnopqrstuvwxyz123456"),
            ScrubDecision::DropSecret {
                rule: SecretRuleKind::OpenAiOrAnthropicKey
            }
        );
        assert_eq!(
            s.inspect("sk-ant-api03-abcdefghijklmnopqrstuvwxyz123456"),
            ScrubDecision::DropSecret {
                rule: SecretRuleKind::OpenAiOrAnthropicKey
            }
        );

        // GitHub
        assert_eq!(
            s.inspect("ghp_1234567890abcdefghijklmnopqrstuvwx"),
            ScrubDecision::DropSecret {
                rule: SecretRuleKind::GitHubToken
            }
        );
        assert_eq!(
            s.inspect("github_pat_11AABBCC0123456789_abcdefghijklmnop"),
            ScrubDecision::DropSecret {
                rule: SecretRuleKind::GitHubToken
            }
        );

        // AWS
        assert_eq!(
            s.inspect("AKIAIOSFODNN7EXAMPLE"),
            ScrubDecision::DropSecret {
                rule: SecretRuleKind::AwsAccessKey
            }
        );

        // Google AIza & GOCSPX
        assert_eq!(
            s.inspect_detailed("AIzaSyD-9xK2mP4qR7vL8nT1wZ3bC5fH6jM0nQ9"),
            Some((
                SecretRuleKind::GenericHighEntropySecret,
                DetailedSecretKind::GoogleApiKey
            ))
        );
        assert_eq!(
            s.inspect_detailed("GOCSPX-k9XmP2vL8qR4wN7zT1yB5cF0hJ"),
            Some((
                SecretRuleKind::GenericHighEntropySecret,
                DetailedSecretKind::GoogleOAuthSecret
            ))
        );

        // Slack
        assert_eq!(
            s.inspect_detailed("xoxb-123456789012-123456789012-abcdefghijklmnop"),
            Some((
                SecretRuleKind::GenericHighEntropySecret,
                DetailedSecretKind::SlackToken
            ))
        );

        // PEM Private Key
        assert_eq!(
            s.inspect(
                "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----"
            ),
            ScrubDecision::DropSecret {
                rule: SecretRuleKind::PrivateKeyPem
            }
        );

        // JWT
        assert_eq!(
            s.inspect("eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c"),
            ScrubDecision::DropSecret {
                rule: SecretRuleKind::JwtToken
            }
        );

        // Bearer token
        assert_eq!(
            s.inspect("Authorization: Bearer aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789"),
            ScrubDecision::DropSecret {
                rule: SecretRuleKind::BearerToken
            }
        );
    }

    #[test]
    fn detects_high_entropy_lines_without_false_positives() {
        let s = SecretScrubber::new();

        // Env assignment secret
        assert_eq!(
            s.inspect("STRIPE_SECRET_KEY=k9XmP2vL8qR4wN7zT1yB5cF0hJ3mQ"),
            ScrubDecision::DropSecret {
                rule: SecretRuleKind::GenericHighEntropySecret
            }
        );

        // Standalone high-entropy secret token
        assert_eq!(
            s.inspect("9xK2mP4$qR7vL8nT1wZ3bC5fH6jM0nQ9pA2sD4"),
            ScrubDecision::DropSecret {
                rule: SecretRuleKind::GenericHighEntropySecret
            }
        );

        // Normal developer text, URLs, paths, UUIDs, git SHAs, placeholders must be allowed.
        assert_eq!(
            s.inspect("cargo test --workspace --all-targets"),
            ScrubDecision::Allow
        );
        assert_eq!(
            s.inspect("https://github.com/toprail-dev/toprail/pull/123"),
            ScrubDecision::Allow
        );
        assert_eq!(
            s.inspect("/Users/dev/projects/toprail/crates/toprail-core/src/pricing.rs"),
            ScrubDecision::Allow
        );
        assert_eq!(
            s.inspect("550e8400-e29b-41d4-a716-446655440000"),
            ScrubDecision::Allow
        );
        assert_eq!(
            s.inspect("25cdb849f8b927c4016b1d340d6502a8146b78f1"),
            ScrubDecision::Allow
        );
        assert_eq!(
            s.inspect("OPENAI_API_KEY=${OPENAI_API_KEY}"),
            ScrubDecision::Allow
        );
    }

    #[test]
    fn redacts_embedded_secrets_in_command_strings() {
        let s = SecretScrubber::new();
        let cmd = "curl -H 'Authorization: Bearer aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789' https://api.example.com";
        let redacted = s.redact(cmd);
        assert!(redacted.contains("[REDACTED]"));
        assert!(!redacted.contains("aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789"));
        assert!(redacted.contains("https://api.example.com"));
    }
}
