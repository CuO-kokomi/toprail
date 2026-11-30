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

/// Decision returned when evaluating clipboard or log content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ScrubDecision {
    Allow,
    DropSecret { rule: SecretRuleKind },
}

/// Defense-in-depth secret scrubber for the opt-in Clipboard widget and hook logs.
pub struct SecretScrubber {
    rules: Vec<(SecretRuleKind, Regex)>,
}

impl Default for SecretScrubber {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretScrubber {
    pub fn new() -> Self {
        let patterns: &[(SecretRuleKind, &str)] = &[
            (SecretRuleKind::PrivateKeyPem, r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----"),
            (SecretRuleKind::OpenAiOrAnthropicKey, r"\b(?:sk-(?:proj-|ant-|live-|test-)?[A-Za-z0-9_\-]{20,})\b"),
            (SecretRuleKind::GitHubToken, r"\b(?:ghp|gho|ghu|ghs|ghr|github_pat)_[A-Za-z0-9_]{20,}\b"),
            (SecretRuleKind::AwsAccessKey, r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b"),
            (SecretRuleKind::JwtToken, r"\beyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}\b"),
            (SecretRuleKind::BearerToken, r"(?i)\bBearer\s+[A-Za-z0-9\-._~+/]{20,}=*"),
        ];

        let rules = patterns
            .iter()
            .filter_map(|(kind, pat)| Regex::new(pat).ok().map(|re| (*kind, re)))
            .collect();

        Self { rules }
    }

    pub fn inspect(&self, text: &str) -> ScrubDecision {
        for (kind, re) in &self.rules {
            if re.is_match(text) {
                return ScrubDecision::DropSecret { rule: *kind };
            }
        }
        ScrubDecision::Allow
    }
}
