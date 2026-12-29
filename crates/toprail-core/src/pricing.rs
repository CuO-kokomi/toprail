use std::collections::HashMap;
use std::path::Path;

use chrono::{DateTime, Duration, Local, Timelike, Utc};
use serde::{Deserialize, Serialize};

use crate::agent::AgentId;
use crate::error::CoreError;
use crate::history::SessionHistoryEntry;
use crate::usage::{
    AgentCostBreakdown, AgentUsageSnapshot, CostBasis, CostSummary, CostWindowBreakdown,
    ModelBreakdown, ProjectBreakdown, SpendBucket, TelemetrySource, TokenTotals,
};

/// Default disk cache freshness TTL for fetched LiteLLM pricing snapshots (24 hours).
pub const DEFAULT_PRICING_CACHE_TTL_SECS: u64 = 24 * 60 * 60;

/// Filename for the cached LiteLLM `model_prices_and_context_window.json` table.
pub const LITELLM_CACHE_FILENAME: &str = "litellm-pricing-cache.json";

/// Filename for user-maintained local pricing overrides.
pub const CUSTOM_PRICING_FILENAME: &str = "custom-pricing.json";

/// Per-million-token pricing entry compatible with LiteLLM's `model_prices_and_context_window.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ModelPrice {
    pub input_per_million: f64,
    pub output_per_million: f64,
    pub cache_read_per_million: f64,
    pub cache_write_per_million: f64,
    /// Optional tiered threshold (e.g., 200_000 tokens for Claude / Gemini long-context pricing).
    pub long_context_threshold: Option<u64>,
    pub long_context_multiplier: Option<f64>,
    pub max_context_tokens: Option<u64>,
}

/// Detailed per-token-class USD breakdown produced by [`PricingTable::calculate_cost_breakdown`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct CostBreakdown {
    pub input_usd: f64,
    pub output_usd: f64,
    pub cache_read_usd: f64,
    pub cache_write_usd: f64,
    pub reasoning_usd: f64,
    pub total_usd: f64,
    pub long_context_applied: bool,
}

/// Normalized usage sample consumed by [`PricingTable::aggregate_cost_summary`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct UsageRecord {
    pub agent_id: AgentId,
    pub session_id: String,
    pub cwd: String,
    pub project_name: String,
    pub model: Option<String>,
    pub tokens: TokenTotals,
    /// Optional USD figure explicitly reported by the agent (e.g. Claude statusLine or OpenCode DB).
    pub reported_cost_usd: Option<f64>,
    pub cost_basis: CostBasis,
    pub timestamp: DateTime<Utc>,
}

/// Minimal deserialization schema for entries inside LiteLLM's `model_prices_and_context_window.json`.
#[derive(Debug, Deserialize)]
struct LiteLlmRawEntry {
    #[serde(default)]
    input_cost_per_token: Option<f64>,
    #[serde(default)]
    output_cost_per_token: Option<f64>,
    #[serde(default)]
    cache_read_input_token_cost: Option<f64>,
    #[serde(default)]
    cache_creation_input_token_cost: Option<f64>,
    #[serde(default)]
    input_cost_per_token_above_200k_tokens: Option<f64>,
    #[serde(default)]
    max_input_tokens: Option<u64>,
    #[serde(default)]
    max_tokens: Option<u64>,
}

/// On-disk envelope for cached pricing tables.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
struct CachedPricingFile {
    updated_at: DateTime<Utc>,
    models: HashMap<String, ModelPrice>,
}

/// Offline-capable pricing catalog that maps model IDs to API-equivalent USD costs.
///
/// Supports:
/// - Rich bundled offline snapshot (Anthropic Claude 4/3.7/3.5, OpenAI GPT-5/4.1/o3/o4-mini,
///   Google Gemini 4/3/2.5, DeepSeek, Qwen, Kimi, GLM)
/// - LiteLLM `model_prices_and_context_window.json` ingestion & 24h disk cache
/// - User `custom-pricing.json` overrides (highest precedence)
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct PricingTable {
    pub models: HashMap<String, ModelPrice>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl Default for PricingTable {
    fn default() -> Self {
        Self::with_builtin_defaults()
    }
}

impl PricingTable {
    /// Bundled offline baseline snapshot covering major Claude, OpenAI/Codex, Gemini,
    /// and open-weight models used across all supported coding agents.
    pub fn with_builtin_defaults() -> Self {
        let mut models = HashMap::new();

        let mut insert = |name: &str, price: ModelPrice| {
            models.insert(name.to_string(), price);
        };

        // ------------------------------------------------------------------
        // Anthropic Claude (5.x / 4.x / 3.7 / 3.5 / 3)
        // ------------------------------------------------------------------
        let claude_opus_4 = ModelPrice {
            input_per_million: 15.0,
            output_per_million: 75.0,
            cache_read_per_million: 1.5,
            cache_write_per_million: 18.75,
            long_context_threshold: Some(200_000),
            long_context_multiplier: Some(2.0),
            max_context_tokens: Some(1_000_000),
        };
        for key in [
            "claude-opus-5-5",
            "claude-opus-5",
            "claude-5-opus",
            "claude-opus-4-8",
            "claude-opus-4-7",
            "claude-opus-4-6",
            "claude-opus-4-5",
            "claude-opus-4-1",
            "claude-opus-4",
            "claude-4-opus",
            "claude-3-opus",
        ] {
            insert(key, claude_opus_4.clone());
        }

        let claude_sonnet_4 = ModelPrice {
            input_per_million: 3.0,
            output_per_million: 15.0,
            cache_read_per_million: 0.3,
            cache_write_per_million: 3.75,
            long_context_threshold: Some(200_000),
            long_context_multiplier: Some(2.0),
            max_context_tokens: Some(1_000_000),
        };
        for key in [
            "claude-sonnet-5-5",
            "claude-sonnet-5",
            "claude-5-sonnet",
            "claude-fable-5",
            "claude-sonnet-4-6",
            "claude-sonnet-4-5",
            "claude-sonnet-4",
            "claude-4-sonnet",
        ] {
            insert(key, claude_sonnet_4.clone());
        }

        let claude_37_35_sonnet = ModelPrice {
            input_per_million: 3.0,
            output_per_million: 15.0,
            cache_read_per_million: 0.3,
            cache_write_per_million: 3.75,
            long_context_threshold: None,
            long_context_multiplier: None,
            max_context_tokens: Some(200_000),
        };
        for key in ["claude-3-7-sonnet", "claude-3-5-sonnet"] {
            insert(key, claude_37_35_sonnet.clone());
        }

        let claude_haiku_45 = ModelPrice {
            input_per_million: 0.8,
            output_per_million: 4.0,
            cache_read_per_million: 0.08,
            cache_write_per_million: 1.0,
            long_context_threshold: None,
            long_context_multiplier: None,
            max_context_tokens: Some(200_000),
        };
        for key in [
            "claude-haiku-5-5",
            "claude-haiku-5",
            "claude-5-haiku",
            "claude-haiku-4-5",
            "claude-haiku-4",
            "claude-3-5-haiku",
        ] {
            insert(key, claude_haiku_45.clone());
        }

        insert(
            "claude-3-haiku",
            ModelPrice {
                input_per_million: 0.25,
                output_per_million: 1.25,
                cache_read_per_million: 0.03,
                cache_write_per_million: 0.3,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(200_000),
            },
        );

        // ------------------------------------------------------------------
        // OpenAI / Codex (GPT-6 / GPT-5 / 4.1 / 4o / o3 / o4-mini)
        // ------------------------------------------------------------------
        let gpt5 = ModelPrice {
            input_per_million: 1.25,
            output_per_million: 10.0,
            cache_read_per_million: 0.125,
            cache_write_per_million: 1.25,
            long_context_threshold: None,
            long_context_multiplier: None,
            max_context_tokens: Some(400_000),
        };
        for key in [
            "gpt-6",
            "gpt-5-4",
            "gpt-5-3-codex",
            "gpt-5-2-codex",
            "gpt-5-1-codex",
            "gpt-5-codex",
            "gpt-5",
        ] {
            insert(key, gpt5.clone());
        }
        insert(
            "gpt-5-mini",
            ModelPrice {
                input_per_million: 0.25,
                output_per_million: 2.0,
                cache_read_per_million: 0.025,
                cache_write_per_million: 0.25,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(400_000),
            },
        );
        insert(
            "gpt-5-nano",
            ModelPrice {
                input_per_million: 0.05,
                output_per_million: 0.4,
                cache_read_per_million: 0.005,
                cache_write_per_million: 0.05,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(400_000),
            },
        );
        insert(
            "gpt-4-1",
            ModelPrice {
                input_per_million: 2.0,
                output_per_million: 8.0,
                cache_read_per_million: 0.5,
                cache_write_per_million: 2.0,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(1_047_576),
            },
        );
        insert(
            "gpt-4-1-mini",
            ModelPrice {
                input_per_million: 0.4,
                output_per_million: 1.6,
                cache_read_per_million: 0.1,
                cache_write_per_million: 0.4,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(1_047_576),
            },
        );
        insert(
            "gpt-4-1-nano",
            ModelPrice {
                input_per_million: 0.1,
                output_per_million: 0.4,
                cache_read_per_million: 0.025,
                cache_write_per_million: 0.1,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(1_047_576),
            },
        );
        insert(
            "gpt-4o",
            ModelPrice {
                input_per_million: 2.5,
                output_per_million: 10.0,
                cache_read_per_million: 1.25,
                cache_write_per_million: 2.5,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(128_000),
            },
        );
        insert(
            "gpt-4o-mini",
            ModelPrice {
                input_per_million: 0.15,
                output_per_million: 0.6,
                cache_read_per_million: 0.075,
                cache_write_per_million: 0.15,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(128_000),
            },
        );
        insert(
            "o3",
            ModelPrice {
                input_per_million: 2.0,
                output_per_million: 8.0,
                cache_read_per_million: 0.5,
                cache_write_per_million: 2.0,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(200_000),
            },
        );
        insert(
            "o3-pro",
            ModelPrice {
                input_per_million: 20.0,
                output_per_million: 80.0,
                cache_read_per_million: 5.0,
                cache_write_per_million: 20.0,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(200_000),
            },
        );
        let o4_mini = ModelPrice {
            input_per_million: 1.1,
            output_per_million: 4.4,
            cache_read_per_million: 0.275,
            cache_write_per_million: 1.1,
            long_context_threshold: None,
            long_context_multiplier: None,
            max_context_tokens: Some(200_000),
        };
        insert("o4-mini", o4_mini.clone());
        insert("o3-mini", o4_mini);
        insert(
            "codex-mini-latest",
            ModelPrice {
                input_per_million: 1.5,
                output_per_million: 6.0,
                cache_read_per_million: 0.375,
                cache_write_per_million: 1.5,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(200_000),
            },
        );

        // ------------------------------------------------------------------
        // Google Gemini (4 / 3.8 / 3 / 2.5 / 2.0 / 1.5)
        // ------------------------------------------------------------------
        let gemini_pro = ModelPrice {
            input_per_million: 1.25,
            output_per_million: 10.0,
            cache_read_per_million: 0.31,
            cache_write_per_million: 1.25,
            long_context_threshold: Some(200_000),
            long_context_multiplier: Some(2.0),
            max_context_tokens: Some(1_048_576),
        };
        for key in [
            "gemini-4-pro",
            "gemini-4-neon",
            "gemini-4-carbon",
            "gemini-4-ultra",
            "gemini-3-8-pro",
            "gemini-3-5-pro",
            "gemini-3-pro",
            "gemini-2-5-pro",
        ] {
            insert(key, gemini_pro.clone());
        }
        insert(
            "gemini-1-5-pro",
            ModelPrice {
                input_per_million: 1.25,
                output_per_million: 5.0,
                cache_read_per_million: 0.3125,
                cache_write_per_million: 1.25,
                long_context_threshold: Some(128_000),
                long_context_multiplier: Some(2.0),
                max_context_tokens: Some(2_000_000),
            },
        );
        let gemini_flash = ModelPrice {
            input_per_million: 0.15,
            output_per_million: 0.60,
            cache_read_per_million: 0.0375,
            cache_write_per_million: 0.15,
            long_context_threshold: None,
            long_context_multiplier: None,
            max_context_tokens: Some(1_048_576),
        };
        for key in [
            "gemini-4-flash",
            "gemini-4-hydrogen",
            "gemini-3-8-flash",
            "gemini-3-5-flash",
            "gemini-3-flash",
            "gemini-2-5-flash",
        ] {
            insert(key, gemini_flash.clone());
        }
        insert(
            "gemini-2-5-flash-lite",
            ModelPrice {
                input_per_million: 0.10,
                output_per_million: 0.40,
                cache_read_per_million: 0.025,
                cache_write_per_million: 0.10,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(1_048_576),
            },
        );
        insert(
            "gemini-2-0-flash",
            ModelPrice {
                input_per_million: 0.10,
                output_per_million: 0.40,
                cache_read_per_million: 0.025,
                cache_write_per_million: 0.10,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(1_048_576),
            },
        );

        // ------------------------------------------------------------------
        // DeepSeek & popular open-weight / OpenCode coding models
        // ------------------------------------------------------------------
        let deepseek_r1 = ModelPrice {
            input_per_million: 0.55,
            output_per_million: 2.19,
            cache_read_per_million: 0.14,
            cache_write_per_million: 0.55,
            long_context_threshold: None,
            long_context_multiplier: None,
            max_context_tokens: Some(128_000),
        };
        for key in ["deepseek-reasoner", "deepseek-r1", "deepseek-v4-pro"] {
            insert(key, deepseek_r1.clone());
        }

        let deepseek_chat = ModelPrice {
            input_per_million: 0.27,
            output_per_million: 1.10,
            cache_read_per_million: 0.07,
            cache_write_per_million: 0.27,
            long_context_threshold: None,
            long_context_multiplier: None,
            max_context_tokens: Some(128_000),
        };
        for key in ["deepseek-chat", "deepseek-v3", "deepseek-v4"] {
            insert(key, deepseek_chat.clone());
        }

        let deepseek_flash = ModelPrice {
            input_per_million: 0.14,
            output_per_million: 0.55,
            cache_read_per_million: 0.035,
            cache_write_per_million: 0.14,
            long_context_threshold: None,
            long_context_multiplier: None,
            max_context_tokens: Some(128_000),
        };
        for key in ["deepseek-v4-1-flash", "deepseek-v4-flash", "deepseek-flash"] {
            insert(key, deepseek_flash.clone());
        }

        let qwen_coder = ModelPrice {
            input_per_million: 0.30,
            output_per_million: 1.20,
            cache_read_per_million: 0.06,
            cache_write_per_million: 0.30,
            long_context_threshold: None,
            long_context_multiplier: None,
            max_context_tokens: Some(262_144),
        };
        for key in ["qwen3-coder", "qwen3", "qwen2-5"] {
            insert(key, qwen_coder.clone());
        }

        let kimi = ModelPrice {
            input_per_million: 0.60,
            output_per_million: 2.50,
            cache_read_per_million: 0.15,
            cache_write_per_million: 0.60,
            long_context_threshold: None,
            long_context_multiplier: None,
            max_context_tokens: Some(256_000),
        };
        for key in ["kimi-k3", "kimi-k2"] {
            insert(key, kimi.clone());
        }

        let glm = ModelPrice {
            input_per_million: 0.50,
            output_per_million: 2.00,
            cache_read_per_million: 0.10,
            cache_write_per_million: 0.50,
            long_context_threshold: None,
            long_context_multiplier: None,
            max_context_tokens: Some(200_000),
        };
        for key in ["glm-5", "glm-4"] {
            insert(key, glm.clone());
        }

        Self {
            models,
            updated_at: None,
        }
    }

    /// Loads bundled defaults, overlays a fresh disk cache (24h TTL) if present,
    /// and finally applies any user `custom-pricing.json` overrides.
    pub fn load_from_dir(dir: &Path, now: DateTime<Utc>) -> Self {
        Self::load_from_dir_with_ttl(dir, now, DEFAULT_PRICING_CACHE_TTL_SECS)
    }

    /// Loads defaults + cache (with explicit TTL) + `custom-pricing.json` overrides.
    pub fn load_from_dir_with_ttl(dir: &Path, now: DateTime<Utc>, ttl_secs: u64) -> Self {
        let mut table = Self::with_builtin_defaults();

        let cache_path = dir.join(LITELLM_CACHE_FILENAME);
        if cache_path.is_file() {
            if let Ok(raw) = std::fs::read_to_string(&cache_path) {
                if let Ok(cached) = serde_json::from_str::<CachedPricingFile>(&raw) {
                    let age = (now - cached.updated_at).num_seconds();
                    if age >= 0 && (age as u64) <= ttl_secs {
                        for (k, v) in cached.models {
                            table.models.insert(normalize_model_key(&k), v);
                        }
                        table.updated_at = Some(cached.updated_at);
                    }
                } else if Self::is_file_fresh(&cache_path, now, ttl_secs) {
                    // Also allow raw LiteLLM JSON saved directly to the cache file.
                    if table.merge_litellm_json(&raw).is_ok() {
                        table.updated_at = file_mtime_utc(&cache_path);
                    }
                }
            }
        }

        let custom_path = dir.join(CUSTOM_PRICING_FILENAME);
        if custom_path.is_file() {
            let _ = table.apply_custom_overrides_file(&custom_path);
        }

        table
    }

    /// Returns `true` if `path` exists and its modification time is within `ttl_secs` of `now`.
    pub fn is_file_fresh(path: &Path, now: DateTime<Utc>, ttl_secs: u64) -> bool {
        let Some(mtime) = file_mtime_utc(path) else {
            return false;
        };
        let age = (now - mtime).num_seconds();
        age >= 0 && (age as u64) <= ttl_secs
    }

    /// Persists the current pricing catalog to disk with a timestamp for 24h TTL caching.
    pub fn save_cache(&self, path: &Path, now: DateTime<Utc>) -> Result<(), CoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let payload = CachedPricingFile {
            updated_at: now,
            models: self.models.clone(),
        };
        let content = serde_json::to_string_pretty(&payload)?;
        std::fs::write(path, content)?;
        Ok(())
    }

    /// Merges a LiteLLM `model_prices_and_context_window.json` payload into this table.
    ///
    /// Returns the number of valid pricing entries imported.
    pub fn merge_litellm_json(&mut self, json: &str) -> Result<usize, CoreError> {
        let root: HashMap<String, serde_json::Value> = serde_json::from_str(json)?;
        let mut imported = 0usize;

        for (raw_key, val) in root {
            if raw_key == "sample_spec" || !val.is_object() {
                continue;
            }
            let Ok(entry) = serde_json::from_value::<LiteLlmRawEntry>(val) else {
                continue;
            };
            let (Some(in_tok), Some(out_tok)) =
                (entry.input_cost_per_token, entry.output_cost_per_token)
            else {
                continue;
            };
            if in_tok < 0.0 || out_tok < 0.0 {
                continue;
            }

            let input_per_million = in_tok * 1_000_000.0;
            let output_per_million = out_tok * 1_000_000.0;
            let cache_read_per_million = entry
                .cache_read_input_token_cost
                .map(|v| (v * 1_000_000.0).max(0.0))
                .unwrap_or(input_per_million * 0.1);
            let cache_write_per_million = entry
                .cache_creation_input_token_cost
                .map(|v| (v * 1_000_000.0).max(0.0))
                .unwrap_or(input_per_million);

            let (long_context_threshold, long_context_multiplier) =
                match entry.input_cost_per_token_above_200k_tokens {
                    Some(above) if in_tok > 0.0 && above > in_tok => {
                        (Some(200_000), Some(above / in_tok))
                    }
                    _ => (None, None),
                };

            let key = normalize_model_key(&raw_key);
            if key.is_empty() {
                continue;
            }

            self.models.insert(
                key,
                ModelPrice {
                    input_per_million,
                    output_per_million,
                    cache_read_per_million,
                    cache_write_per_million,
                    long_context_threshold,
                    long_context_multiplier,
                    max_context_tokens: entry.max_input_tokens.or(entry.max_tokens),
                },
            );
            imported += 1;
        }

        if imported > 0 {
            self.updated_at = Some(Utc::now());
        }
        Ok(imported)
    }

    /// Loads and applies `custom-pricing.json` overrides from disk.
    pub fn apply_custom_overrides_file(&mut self, path: &Path) -> Result<usize, CoreError> {
        let raw = std::fs::read_to_string(path)?;
        self.apply_custom_overrides_json(&raw)
    }

    /// Applies user pricing overrides JSON. Accepts either native `HashMap<String, ModelPrice>`
    /// or LiteLLM `model_prices_and_context_window.json` format.
    pub fn apply_custom_overrides_json(&mut self, json: &str) -> Result<usize, CoreError> {
        if let Ok(native) = serde_json::from_str::<HashMap<String, ModelPrice>>(json) {
            let count = native.len();
            for (k, v) in native {
                self.models.insert(normalize_model_key(&k), v);
            }
            return Ok(count);
        }
        self.merge_litellm_json(json)
    }

    /// Resolves exact or longest-prefix matched model pricing.
    ///
    /// Handles provider prefixes (`anthropic/`, `openai/`, `google/`, `vertex_ai/`, `openrouter/`),
    /// dot vs hyphen version punctuation (`claude-3.5-sonnet` vs `claude-3-5-sonnet`),
    /// and trailing release date stamps (`-20250514`, `-2025-04-14`).
    pub fn lookup(&self, model: &str) -> Option<&ModelPrice> {
        let normalized = normalize_model_key(model);
        if normalized.is_empty() {
            return None;
        }

        if let Some(price) = self.models.get(&normalized) {
            return Some(price);
        }

        let trimmed_date = strip_date_suffix(&normalized);
        if let Some(price) = self.models.get(trimmed_date) {
            return Some(price);
        }

        // Longest matching prefix wins (so `gpt-5-mini` beats `gpt-5`).
        if let Some((_, price)) = self
            .models
            .iter()
            .filter(|(key, _)| {
                let k = key.as_str();
                trimmed_date.starts_with(k)
                    && (trimmed_date.len() == k.len()
                        || trimmed_date.as_bytes().get(k.len()) == Some(&b'-'))
            })
            .max_by_key(|(key, _)| key.len())
        {
            return Some(price);
        }

        // Known model family fallback so newer point releases / effort suffixes
        // (e.g., `gemini-4-neon-xhigh`, `claude-opus-5-5-high`, `gpt-6-2-astra`)
        // never silently collapse to `$0.00`, while unknown custom models still
        // return `None` until supplied via LiteLLM cache or `custom-pricing.json`.
        self.lookup_known_family(trimmed_date)
    }

    fn lookup_known_family(&self, normalized: &str) -> Option<&ModelPrice> {
        let fallback_key = if normalized.starts_with("claude-") {
            if normalized.contains("opus") {
                "claude-opus-4"
            } else if normalized.contains("haiku") {
                "claude-haiku-4-5"
            } else {
                "claude-sonnet-4"
            }
        } else if normalized.starts_with("gemini-") {
            if normalized.contains("flash")
                || normalized.contains("lite")
                || normalized.contains("hydrogen")
                || normalized.contains("mini")
            {
                "gemini-4-flash"
            } else {
                "gemini-4-pro"
            }
        } else if normalized.starts_with("gpt-") {
            if normalized.contains("nano") {
                "gpt-5-nano"
            } else if normalized.contains("mini") {
                "gpt-5-mini"
            } else {
                "gpt-5"
            }
        } else if normalized.starts_with("codex-") {
            "gpt-5-codex"
        } else if normalized.starts_with("o1-")
            || normalized.starts_with("o3-")
            || normalized.starts_with("o4-")
            || matches!(normalized, "o1" | "o3" | "o4")
        {
            if normalized.contains("pro") {
                "o3-pro"
            } else if normalized.contains("mini") {
                "o4-mini"
            } else {
                "o3"
            }
        } else if normalized.starts_with("deepseek-") {
            if normalized.contains("flash") {
                "deepseek-flash"
            } else if normalized.contains("r1")
                || normalized.contains("reasoner")
                || normalized.contains("pro")
            {
                "deepseek-reasoner"
            } else {
                "deepseek-chat"
            }
        } else if normalized.starts_with("qwen") {
            "qwen3-coder"
        } else if normalized.starts_with("kimi-") {
            "kimi-k2"
        } else if normalized.starts_with("glm-") {
            "glm-5"
        } else {
            return None;
        };

        self.models.get(fallback_key)
    }

    /// Computes detailed per-token-class API-equivalent USD cost.
    pub fn calculate_cost_breakdown(
        &self,
        model: &str,
        tokens: &TokenTotals,
    ) -> Option<CostBreakdown> {
        let price = self.lookup(model)?;
        let context_size = tokens
            .input_tokens
            .saturating_add(tokens.cache_read_tokens)
            .saturating_add(tokens.cache_write_tokens);
        let (mult, long_context_applied) =
            match (price.long_context_threshold, price.long_context_multiplier) {
                (Some(threshold), Some(m)) if context_size > threshold => (m, true),
                _ => (1.0, false),
            };

        let input_usd = (tokens.input_tokens as f64 / 1_000_000.0) * price.input_per_million * mult;
        let output_usd =
            (tokens.output_tokens as f64 / 1_000_000.0) * price.output_per_million * mult;
        let reasoning_usd =
            (tokens.reasoning_tokens as f64 / 1_000_000.0) * price.output_per_million * mult;
        let cache_read_usd =
            (tokens.cache_read_tokens as f64 / 1_000_000.0) * price.cache_read_per_million * mult;
        let cache_write_usd =
            (tokens.cache_write_tokens as f64 / 1_000_000.0) * price.cache_write_per_million * mult;
        let total_usd = input_usd + output_usd + reasoning_usd + cache_read_usd + cache_write_usd;

        Some(CostBreakdown {
            input_usd,
            output_usd,
            cache_read_usd,
            cache_write_usd,
            reasoning_usd,
            total_usd,
            long_context_applied,
        })
    }

    /// Computes API-equivalent USD cost for the given model and token breakdown.
    pub fn calculate_cost_usd(&self, model: &str, tokens: &TokenTotals) -> Option<f64> {
        self.calculate_cost_breakdown(model, tokens)
            .map(|b| b.total_usd)
    }

    /// Aggregates usage records and per-agent quota snapshots into a unified [`CostSummary`].
    ///
    /// Preserves explicit [`CostBasis::SubscriptionQuota`] snapshots supplied by agents (e.g.
    /// Claude `statusLine` or Codex rollout `rate_limits`) while clearly tagging estimated
    /// token-derived entries as [`CostBasis::ApiEquivalent`].
    pub fn aggregate_cost_summary(
        &self,
        records: &[UsageRecord],
        mut agent_snapshots: HashMap<AgentId, AgentUsageSnapshot>,
        now: DateTime<Utc>,
    ) -> CostSummary {
        let start_of_today = crate::usage::local_day_start(now);
        let cutoff_1h = now - Duration::hours(1);
        let cutoff_7d = now - Duration::days(7);
        let cutoff_30d = now - Duration::days(30);

        let mut today_usd = 0.0;
        let mut last_1h_usd = 0.0;
        let mut last_7d_usd = 0.0;
        let mut last_30d_usd = 0.0;
        let mut today_tokens = TokenTotals::default();
        let mut last_7d_tokens = TokenTotals::default();

        let mut today_acc = WindowAccumulator::default();
        let mut last_7d_acc = WindowAccumulator::default();
        let mut last_30d_acc = WindowAccumulator::default();

        let mut project_map: HashMap<String, ProjectBreakdown> = HashMap::new();
        let mut agent_today_tokens: HashMap<AgentId, TokenTotals> = HashMap::new();
        let mut agent_today_usd: HashMap<AgentId, f64> = HashMap::new();
        let mut agent_last_model: HashMap<AgentId, (DateTime<Utc>, String)> = HashMap::new();
        let mut agent_basis: HashMap<AgentId, CostBasis> = HashMap::new();

        for rec in records {
            if rec.timestamp > now || rec.timestamp < cutoff_30d {
                continue;
            }
            // Recompute via PricingTable whenever reported cost is absent or a stale 0.0 on non-zero tokens.
            let cost_usd = rec
                .reported_cost_usd
                .filter(|&c| c > 0.0 || rec.tokens.total_tokens() == 0)
                .or_else(|| {
                    rec.model
                        .as_deref()
                        .and_then(|m| self.calculate_cost_usd(m, &rec.tokens))
                });
            let unpriced = cost_usd.is_none() && rec.tokens.total_tokens() > 0;
            let cost_usd = cost_usd.unwrap_or(0.0);
            last_30d_usd += cost_usd;
            let local = rec.timestamp.with_timezone(&Local);
            let day = local.date_naive().to_string();
            last_30d_acc.add(rec, cost_usd, unpriced, &day);
            // Keep the legacy fleet-wide 30d list for older consumers.
            add_project(&mut project_map, rec, cost_usd, unpriced);

            if rec.timestamp >= cutoff_7d {
                last_7d_usd += cost_usd;
                last_7d_tokens += rec.tokens;
                last_7d_acc.add(rec, cost_usd, unpriced, &day);
            }

            if rec.timestamp >= start_of_today {
                today_usd += cost_usd;
                today_tokens += rec.tokens;
                today_acc.add(rec, cost_usd, unpriced, &(local.hour() / 6).to_string());
                *agent_today_tokens.entry(rec.agent_id.clone()).or_default() += rec.tokens;
                *agent_today_usd.entry(rec.agent_id.clone()).or_insert(0.0) += cost_usd;
                agent_basis
                    .entry(rec.agent_id.clone())
                    .or_insert(rec.cost_basis);
                if let Some(m) = &rec.model {
                    let replace = agent_last_model
                        .get(&rec.agent_id)
                        .map(|(ts, _)| rec.timestamp >= *ts)
                        .unwrap_or(true);
                    if replace {
                        agent_last_model.insert(rec.agent_id.clone(), (rec.timestamp, m.clone()));
                    }
                }
            }

            if rec.timestamp >= cutoff_1h {
                last_1h_usd += cost_usd;
            }
        }

        // Enrich or synthesize per-agent snapshots without clobbering SubscriptionQuota windows.
        for (agent_id, tokens) in agent_today_tokens {
            let computed_usd = agent_today_usd.get(&agent_id).copied().unwrap_or(0.0);
            let latest_model = agent_last_model.get(&agent_id).map(|(_, m)| m.clone());
            let record_basis = agent_basis
                .get(&agent_id)
                .copied()
                .unwrap_or(CostBasis::ApiEquivalent);

            let has_real_usage = tokens.total_tokens() > 0 || computed_usd > 0.0;

            if let Some(snap) = agent_snapshots.get_mut(&agent_id) {
                if tokens.total_tokens() > snap.tokens_today.total_tokens() {
                    snap.tokens_today = tokens;
                }
                if computed_usd > snap.cost_today_usd.unwrap_or(0.0) {
                    snap.cost_today_usd = Some(computed_usd);
                } else if snap.cost_today_usd == Some(0.0) && snap.tokens_today.total_tokens() > 0 {
                    snap.cost_today_usd = None;
                }
                if snap.active_model.is_none() {
                    snap.active_model = latest_model;
                }
                // Preserve SubscriptionQuota whenever real quota windows are present.
                if !snap.windows.is_empty() {
                    snap.cost_basis = CostBasis::SubscriptionQuota;
                }
            } else if has_real_usage {
                agent_snapshots.insert(
                    agent_id.clone(),
                    AgentUsageSnapshot {
                        agent_id,
                        windows: Vec::new(),
                        tokens_today: tokens,
                        cost_today_usd: (computed_usd > 0.0).then_some(computed_usd),
                        cost_basis: record_basis,
                        plan_tier: None,
                        active_model: latest_model,
                        source: TelemetrySource::LocalLogs,
                        updated_at: now,
                    },
                );
            }
        }

        // Drop empty zero-usage local snapshots so UI never displays a misleading "$0.00" dot.
        agent_snapshots.retain(|_, snap| {
            !snap.windows.is_empty()
                || snap.tokens_today.total_tokens() > 0
                || snap.cost_today_usd.unwrap_or(0.0) > 0.0
        });

        let hourly_burn_rate_usd = if last_1h_usd > 0.0 {
            last_1h_usd
        } else if today_usd > 0.0 {
            let elapsed_hours = ((now - start_of_today).num_seconds().max(900) as f64) / 3600.0;
            today_usd / elapsed_hours
        } else {
            0.0
        };

        let last_30d_breakdown = last_30d_acc.into_breakdown();
        let by_model = last_30d_breakdown.by_model.clone();
        let by_project = sorted_projects(project_map);

        CostSummary {
            today_usd,
            last_7d_usd,
            last_30d_usd,
            hourly_burn_rate_usd,
            today_tokens,
            last_7d_tokens,
            by_model,
            by_project,
            by_agent: agent_snapshots,
            today_breakdown: today_acc.into_breakdown(),
            last_7d_breakdown: last_7d_acc.into_breakdown(),
            last_30d_breakdown,
            pricing_updated_at: self.updated_at,
            updated_at: now,
        }
    }

    /// Convenience helper converting [`SessionHistoryEntry`] rows directly into a [`CostSummary`].
    pub fn aggregate_from_history(
        &self,
        entries: &[SessionHistoryEntry],
        agent_snapshots: HashMap<AgentId, AgentUsageSnapshot>,
        now: DateTime<Utc>,
    ) -> CostSummary {
        let records: Vec<UsageRecord> = entries
            .iter()
            .map(|e| UsageRecord {
                agent_id: e.agent_id.clone(),
                session_id: e.id.clone(),
                cwd: e.cwd.clone(),
                project_name: e.project_name.clone(),
                model: e.model.clone(),
                tokens: e.tokens,
                reported_cost_usd: e.cost_usd,
                cost_basis: CostBasis::ApiEquivalent,
                timestamp: e.updated_at,
            })
            .collect();
        self.aggregate_cost_summary(&records, agent_snapshots, now)
    }
}

type ProjectMap = HashMap<String, ProjectBreakdown>;

fn add_project(projects: &mut ProjectMap, rec: &UsageRecord, cost_usd: f64, unpriced: bool) {
    let key = if rec.cwd.is_empty() {
        &rec.project_name
    } else {
        &rec.cwd
    };
    let project = projects
        .entry(key.clone())
        .or_insert_with(|| ProjectBreakdown {
            project_name: rec.project_name.clone(),
            cwd: rec.cwd.clone(),
            tokens: TokenTotals::default(),
            cost_usd: 0.0,
            session_count: 0,
            unpriced: false,
        });
    project.tokens += rec.tokens;
    project.cost_usd += cost_usd;
    project.unpriced |= unpriced;
    project.session_count = project.session_count.saturating_add(1);
}

fn sorted_projects(projects: ProjectMap) -> Vec<ProjectBreakdown> {
    let mut rows: Vec<_> = projects.into_values().collect();
    rows.sort_by(|a, b| {
        b.cost_usd
            .total_cmp(&a.cost_usd)
            .then_with(|| a.project_name.cmp(&b.project_name))
            .then_with(|| a.cwd.cmp(&b.cwd))
    });
    rows
}

#[derive(Default)]
struct WindowAccumulator {
    projects: HashMap<AgentId, ProjectMap>,
    by_time: HashMap<AgentId, HashMap<String, SpendBucket>>,
    total_usd: f64,
    tokens: TokenTotals,
    by_agent: HashMap<AgentId, AgentCostBreakdown>,
    by_model: HashMap<(AgentId, String), ModelBreakdown>,
}

impl WindowAccumulator {
    fn add(&mut self, rec: &UsageRecord, cost_usd: f64, unpriced: bool, period: &str) {
        let bucket = self
            .by_time
            .entry(rec.agent_id.clone())
            .or_default()
            .entry(period.to_owned())
            .or_default();
        bucket.cost_usd += cost_usd;
        bucket.tokens = bucket.tokens.saturating_add(rec.tokens.total_tokens());
        bucket.unpriced |= unpriced;
        add_project(
            self.projects.entry(rec.agent_id.clone()).or_default(),
            rec,
            cost_usd,
            unpriced,
        );
        self.total_usd += cost_usd;
        self.tokens += rec.tokens;

        let a_entry = self
            .by_agent
            .entry(rec.agent_id.clone())
            .or_insert_with(|| AgentCostBreakdown {
                agent_id: rec.agent_id.clone(),
                tokens: TokenTotals::default(),
                cost_usd: 0.0,
                session_count: 0,
                unpriced: false,
            });
        a_entry.tokens += rec.tokens;
        a_entry.cost_usd += cost_usd;
        a_entry.unpriced |= unpriced;
        a_entry.session_count = a_entry.session_count.saturating_add(1);

        let model_name = rec.model.clone().unwrap_or_else(|| "unknown".to_string());
        let m_entry = self
            .by_model
            .entry((rec.agent_id.clone(), model_name.clone()))
            .or_insert_with(|| ModelBreakdown {
                model: model_name,
                agent_id: rec.agent_id.clone(),
                tokens: TokenTotals::default(),
                cost_usd: 0.0,
                session_count: 0,
                unpriced: false,
            });
        m_entry.tokens += rec.tokens;
        m_entry.cost_usd += cost_usd;
        m_entry.unpriced |= unpriced;
        m_entry.session_count = m_entry.session_count.saturating_add(1);
    }

    fn into_breakdown(self) -> CostWindowBreakdown {
        let mut by_agent: Vec<AgentCostBreakdown> = self.by_agent.into_values().collect();
        by_agent.sort_by(|a, b| {
            b.cost_usd
                .total_cmp(&a.cost_usd)
                .then_with(|| b.tokens.total_tokens().cmp(&a.tokens.total_tokens()))
                .then_with(|| a.agent_id.as_str().cmp(b.agent_id.as_str()))
        });

        let mut by_model: Vec<ModelBreakdown> = self.by_model.into_values().collect();
        by_model.sort_by(|a, b| {
            b.cost_usd
                .total_cmp(&a.cost_usd)
                .then_with(|| b.tokens.total_tokens().cmp(&a.tokens.total_tokens()))
                .then_with(|| a.model.cmp(&b.model))
        });

        CostWindowBreakdown {
            by_time: self.by_time,
            projects_by_agent: self
                .projects
                .into_iter()
                .map(|(id, projects)| (id, sorted_projects(projects)))
                .collect(),
            total_usd: self.total_usd,
            tokens: self.tokens,
            by_agent,
            by_model,
        }
    }
}

fn normalize_model_key(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() || trimmed == "<synthetic>" || trimmed == "synthetic" {
        return String::new();
    }
    // Strip provider path prefixes (`openrouter/anthropic/claude-sonnet-4`, `models/gemini-4-neon`).
    let after_slash = trimmed.rsplit('/').next().unwrap_or(&trimmed);
    // Strip Bedrock region prefixes (`us.anthropic.claude-...` -> `claude-...`).
    let after_provider_dot = after_slash
        .strip_prefix("us.anthropic.")
        .or_else(|| after_slash.strip_prefix("eu.anthropic."))
        .or_else(|| after_slash.strip_prefix("anthropic."))
        .or_else(|| after_slash.strip_prefix("openai."))
        .or_else(|| after_slash.strip_prefix("google."))
        .unwrap_or(after_slash);
    // Strip `@version` suffixes (Vertex AI style).
    let without_at = after_provider_dot
        .split('@')
        .next()
        .unwrap_or(after_provider_dot);
    // Strip `:v1` / `:0` Bedrock or Ollama tag suffixes.
    let without_colon = without_at.split(':').next().unwrap_or(without_at);
    // Strip parenthetical effort/display labels (`Gemini 4 Neon (Medium)` -> `gemini 4 neon`).
    let without_parens = without_colon
        .split('(')
        .next()
        .unwrap_or(without_colon)
        .trim();
    // Normalize dots, underscores, and spaces to hyphens and collapse consecutive hyphens.
    let mut out = String::with_capacity(without_parens.len());
    let mut prev_dash = false;
    for ch in without_parens.chars() {
        let mapped = if matches!(ch, '.' | '_' | ' ' | '\t') {
            '-'
        } else {
            ch
        };
        if mapped == '-' {
            if !prev_dash && !out.is_empty() {
                out.push('-');
                prev_dash = true;
            }
        } else {
            out.push(mapped);
            prev_dash = false;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn strip_date_suffix(key: &str) -> &str {
    // Strip `-YYYYMMDD` (9 chars) or `-YYYY-MM-DD` (11 chars) release tags.
    let bytes = key.as_bytes();
    if bytes.len() > 11
        && bytes[bytes.len() - 11] == b'-'
        && bytes[bytes.len() - 6] == b'-'
        && bytes[bytes.len() - 3] == b'-'
        && bytes[bytes.len() - 10..bytes.len() - 6]
            .iter()
            .all(|b| b.is_ascii_digit())
        && bytes[bytes.len() - 5..bytes.len() - 3]
            .iter()
            .all(|b| b.is_ascii_digit())
        && bytes[bytes.len() - 2..].iter().all(|b| b.is_ascii_digit())
    {
        return &key[..bytes.len() - 11];
    }
    if bytes.len() > 9
        && bytes[bytes.len() - 9] == b'-'
        && bytes[bytes.len() - 8..].iter().all(|b| b.is_ascii_digit())
    {
        return &key[..bytes.len() - 9];
    }
    key
}

fn file_mtime_utc(path: &Path) -> Option<DateTime<Utc>> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    Some(DateTime::<Utc>::from(modified))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::{QuotaWindow, QuotaWindowKind};

    fn local_noon() -> DateTime<Utc> {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 24)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap()
            .and_local_timezone(chrono::Local)
            .single()
            .unwrap()
            .to_utc()
    }

    #[test]
    fn resolves_provider_prefixes_dots_dates_and_longest_prefix() {
        let table = PricingTable::with_builtin_defaults();

        assert!(table
            .lookup("anthropic/claude-sonnet-4-6-20260201")
            .is_some());
        assert!(table.lookup("claude-3.7-sonnet-20250219").is_some());
        assert!(table.lookup("openai/gpt-4.1-mini-2025-04-14").is_some());
        assert!(table.lookup("google/gemini-2.5-pro").is_some());
        assert!(table.lookup("gemini-4-pro").is_some());
        assert!(table.lookup("deepseek/deepseek-reasoner").is_some());

        // Longest prefix must distinguish gpt-5-mini from gpt-5.
        let mini = table.lookup("gpt-5-mini-2025-08-07").unwrap();
        let full = table.lookup("gpt-5").unwrap();
        assert!(mini.input_per_million < full.input_per_million);

        // Modern 2025/2026 models across AGY, Claude Code, Codex, Gemini CLI, OpenCode.
        for model in [
            "gemini-4-neon-xhigh",
            "gemini-4-neon-high",
            "gemini-4-neon-medium",
            "models/gemini-4-neon",
            "Gemini 4 Neon (Medium)",
            "gemini-4-carbon-high",
            "gemini-4-hydrogen-tiered-high",
            "gemini-3.8-flash-preview",
            "claude-opus-5-5-high",
            "claude-opus-5-5",
            "claude-sonnet-5-5-low",
            "claude-haiku-5-5",
            "claude-fable-5-1",
            "claude-opus-4-8",
            "gpt-6.2-astra",
            "gpt-5.6-sol",
            "gpt-5.3-codex",
            "deepseek-v4-1-flash-261017",
            "deepseek-v4-pro",
            "deepseek-flash",
            "kimi-k3-1-pro-261024",
            "glm-5.3",
            "Qwen3.8-27B-heretic-ara-NVFP4",
        ] {
            assert!(
                table.lookup(model).is_some(),
                "expected pricing lookup to match model `{model}`"
            );
        }

        // Flash/hydrogen tiers stay cheaper than Pro/neon tiers.
        assert!(
            table
                .lookup("gemini-4-hydrogen-tiered-high")
                .unwrap()
                .input_per_million
                < table
                    .lookup("gemini-4-neon-high")
                    .unwrap()
                    .input_per_million
        );
        // Synthetic placeholder model never matches.
        assert!(table.lookup("<synthetic>").is_none());
    }

    #[test]
    fn aggregate_upgrades_zero_cost_snapshots_and_drops_empty_zero_token_agents() {
        let table = PricingTable::with_builtin_defaults();
        let now = local_noon();

        let records = vec![
            UsageRecord {
                agent_id: AgentId::Antigravity,
                session_id: "agy-1".into(),
                cwd: "/repo/toprail".into(),
                project_name: "toprail".into(),
                model: Some("gemini-4-neon-high".into()),
                tokens: TokenTotals {
                    input_tokens: 1_000_000,
                    output_tokens: 100_000,
                    cache_read_tokens: 2_000_000,
                    ..Default::default()
                },
                reported_cost_usd: Some(0.0), // stale $0.00 must be recomputed
                cost_basis: CostBasis::ApiEquivalent,
                timestamp: now - Duration::minutes(10),
            },
            UsageRecord {
                agent_id: AgentId::Codex,
                session_id: "codex-err".into(),
                cwd: "/repo/toprail".into(),
                project_name: "toprail".into(),
                model: Some("models/gemini-4-neon".into()),
                tokens: TokenTotals::default(),
                reported_cost_usd: None,
                cost_basis: CostBasis::ApiEquivalent,
                timestamp: now - Duration::minutes(5),
            },
        ];

        let mut snapshots = HashMap::new();
        snapshots.insert(
            AgentId::Antigravity,
            AgentUsageSnapshot {
                agent_id: AgentId::Antigravity,
                windows: Vec::new(),
                tokens_today: TokenTotals::default(),
                cost_today_usd: Some(0.0),
                cost_basis: CostBasis::ApiEquivalent,
                plan_tier: None,
                active_model: None,
                source: TelemetrySource::LocalLogs,
                updated_at: now,
            },
        );

        let summary = table.aggregate_cost_summary(&records, snapshots, now);
        let agy = summary.by_agent.get(&AgentId::Antigravity).unwrap();
        assert!(agy.cost_today_usd.unwrap() > 1.0);
        assert_eq!(agy.tokens_today.total_tokens(), 3_100_000);
        // Zero-token errored Codex session must not synthesize a misleading $0.00 snapshot.
        assert!(!summary.by_agent.contains_key(&AgentId::Codex));

        // Single-session statusline $0.02 snapshot must also upgrade to full daily computed cost.
        let mut tiny_sl = HashMap::new();
        tiny_sl.insert(
            AgentId::Antigravity,
            AgentUsageSnapshot {
                agent_id: AgentId::Antigravity,
                windows: Vec::new(),
                tokens_today: TokenTotals {
                    input_tokens: 10_000,
                    output_tokens: 500,
                    ..Default::default()
                },
                cost_today_usd: Some(0.02),
                cost_basis: CostBasis::ApiEquivalent,
                plan_tier: None,
                active_model: Some("Gemini 4 Neon (Medium)".into()),
                source: TelemetrySource::Statusline,
                updated_at: now,
            },
        );
        let upgraded = table.aggregate_cost_summary(&records, tiny_sl, now);
        let agy_up = upgraded.by_agent.get(&AgentId::Antigravity).unwrap();
        assert!(agy_up.cost_today_usd.unwrap() > 1.0);
        assert_eq!(agy_up.tokens_today.total_tokens(), 3_100_000);
    }

    #[test]
    fn calculates_token_classes_and_tiered_long_context() {
        let table = PricingTable::with_builtin_defaults();
        let normal = TokenTotals {
            input_tokens: 100_000,
            output_tokens: 10_000,
            cache_read_tokens: 50_000,
            cache_write_tokens: 20_000,
            reasoning_tokens: 5_000,
        };
        let b_norm = table
            .calculate_cost_breakdown("claude-sonnet-4-6", &normal)
            .unwrap();
        assert!(!b_norm.long_context_applied);
        // input: 0.1 * 3 = 0.30; output: 0.01 * 15 = 0.15; reasoning: 0.005 * 15 = 0.075
        // cache_read: 0.05 * 0.3 = 0.015; cache_write: 0.02 * 3.75 = 0.075 -> total = 0.615
        assert!((b_norm.total_usd - 0.615).abs() < 1e-6);

        // Exceeds 200k prompt context -> 2x long-context multiplier applies.
        let long = TokenTotals {
            input_tokens: 150_000,
            output_tokens: 10_000,
            cache_read_tokens: 100_000,
            cache_write_tokens: 0,
            reasoning_tokens: 0,
        };
        let b_long = table
            .calculate_cost_breakdown("claude-sonnet-4-6", &long)
            .unwrap();
        assert!(b_long.long_context_applied);
        // (0.15*3 + 0.01*15 + 0.10*0.3) * 2 = (0.45 + 0.15 + 0.03) * 2 = 1.26
        assert!((b_long.total_usd - 1.26).abs() < 1e-6);
    }

    #[test]
    fn merges_litellm_json_and_custom_overrides_with_cache_ttl() {
        let mut table = PricingTable::with_builtin_defaults();
        let litellm = r#"{
            "sample_spec": { "input_cost_per_token": 0.0 },
            "acme/nova-coder-v9": {
                "input_cost_per_token": 0.000004,
                "output_cost_per_token": 0.000016,
                "cache_read_input_token_cost": 0.000001,
                "input_cost_per_token_above_200k_tokens": 0.000008,
                "max_input_tokens": 500000
            }
        }"#;
        let imported = table.merge_litellm_json(litellm).unwrap();
        assert_eq!(imported, 1);
        let p = table.lookup("nova-coder-v9").unwrap();
        assert!((p.input_per_million - 4.0).abs() < 1e-6);
        assert_eq!(p.long_context_threshold, Some(200_000));
        assert_eq!(p.long_context_multiplier, Some(2.0));

        // Save cache and verify 24h TTL + custom-pricing.json override precedence.
        let tmp = std::env::temp_dir().join(format!("toprail-pricing-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let now = Utc::now();
        table
            .save_cache(&tmp.join(LITELLM_CACHE_FILENAME), now)
            .unwrap();

        let custom = r#"{
            "nova-coder-v9": {
                "input_per_million": 9.0,
                "output_per_million": 36.0,
                "cache_read_per_million": 0.9,
                "cache_write_per_million": 9.0,
                "long_context_threshold": null,
                "long_context_multiplier": null,
                "max_context_tokens": 500000
            }
        }"#;
        std::fs::write(tmp.join(CUSTOM_PRICING_FILENAME), custom).unwrap();

        // Fresh cache (1h later) + custom override
        let loaded = PricingTable::load_from_dir(&tmp, now + Duration::hours(1));
        assert!((loaded.lookup("nova-coder-v9").unwrap().input_per_million - 9.0).abs() < 1e-6);

        // Fresh cache without custom override loads cached LiteLLM price (4.0)
        std::fs::remove_file(tmp.join(CUSTOM_PRICING_FILENAME)).unwrap();
        let fresh_cached = PricingTable::load_from_dir(&tmp, now + Duration::hours(1));
        assert!(
            (fresh_cached
                .lookup("nova-coder-v9")
                .unwrap()
                .input_per_million
                - 4.0)
                .abs()
                < 1e-6
        );

        // Expired cache (25h later) ignores stale cached entry
        let expired = PricingTable::load_from_dir(&tmp, now + Duration::hours(25));
        assert!(expired.lookup("nova-coder-v9").is_none());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn aggregates_cost_summary_preserving_subscription_vs_api_equiv() {
        let table = PricingTable::with_builtin_defaults();
        let now = local_noon();

        let records = vec![
            UsageRecord {
                agent_id: AgentId::ClaudeCode,
                session_id: "s1".into(),
                cwd: "/repo/toprail".into(),
                project_name: "toprail".into(),
                model: Some("claude-sonnet-4-6".into()),
                tokens: TokenTotals {
                    input_tokens: 100_000,
                    output_tokens: 20_000,
                    ..Default::default()
                },
                reported_cost_usd: None,
                cost_basis: CostBasis::ApiEquivalent,
                timestamp: now - Duration::minutes(15),
            },
            UsageRecord {
                agent_id: AgentId::GeminiCli,
                session_id: "s2".into(),
                cwd: "/repo/toprail".into(),
                project_name: "toprail".into(),
                model: Some("gemini-2.5-pro".into()),
                tokens: TokenTotals {
                    input_tokens: 200_000,
                    output_tokens: 50_000,
                    ..Default::default()
                },
                reported_cost_usd: None,
                cost_basis: CostBasis::ApiEquivalent,
                timestamp: now - Duration::days(3),
            },
            UsageRecord {
                agent_id: AgentId::OpenCode,
                session_id: "s3".into(),
                cwd: "/repo/other".into(),
                project_name: "other".into(),
                model: Some("gpt-5".into()),
                tokens: TokenTotals {
                    input_tokens: 50_000,
                    output_tokens: 10_000,
                    ..Default::default()
                },
                reported_cost_usd: Some(1.50),
                cost_basis: CostBasis::ReportedByAgent,
                timestamp: now - Duration::days(15),
            },
        ];

        let mut snapshots = HashMap::new();
        snapshots.insert(
            AgentId::ClaudeCode,
            AgentUsageSnapshot {
                agent_id: AgentId::ClaudeCode,
                windows: vec![QuotaWindow {
                    id: "five_hour".into(),
                    kind: QuotaWindowKind::RollingHours { hours: 5 },
                    used_percent: 42.0,
                    resets_at: Some(now + Duration::hours(2)),
                }],
                tokens_today: TokenTotals::default(),
                cost_today_usd: None,
                cost_basis: CostBasis::SubscriptionQuota,
                plan_tier: Some("max".into()),
                active_model: None,
                source: TelemetrySource::Statusline,
                updated_at: now,
            },
        );

        let summary = table.aggregate_cost_summary(&records, snapshots, now);
        // s1: 0.1*3 + 0.02*15 = 0.60
        // s2: 0.2*1.25 + 0.05*10 = 0.75
        // s3: reported 1.50
        assert!((summary.today_usd - 0.60).abs() < 1e-6);
        assert!((summary.hourly_burn_rate_usd - 0.60).abs() < 1e-6);
        assert!((summary.last_7d_usd - 1.35).abs() < 1e-6);
        assert!((summary.last_30d_usd - 2.85).abs() < 1e-6);
        assert_eq!(summary.by_model.len(), 3);
        assert_eq!(summary.by_project.len(), 2);
        assert_eq!(summary.by_project[0].project_name, "other");
        assert_eq!(
            summary
                .by_agent
                .get(&AgentId::ClaudeCode)
                .unwrap()
                .cost_basis,
            CostBasis::SubscriptionQuota
        );
    }

    #[test]
    fn dashboard_windows_use_local_dates_scoped_projects_and_known_prices_only() {
        let now = local_noon();
        let midnight = crate::usage::local_day_start(now);
        assert_eq!(now - midnight, Duration::hours(12));
        let record = |agent_id: AgentId, timestamp: DateTime<Utc>, usd, model: &str| UsageRecord {
            agent_id,
            session_id: timestamp.to_string(),
            cwd: "/repo/shared".into(),
            project_name: "shared".into(),
            model: Some(model.to_string()),
            tokens: TokenTotals {
                input_tokens: 5000,
                ..Default::default()
            },
            reported_cost_usd: usd,
            cost_basis: CostBasis::ApiEquivalent,
            timestamp,
        };
        let records = [
            record(AgentId::Codex, midnight, Some(2.), "model"),
            record(AgentId::Codex, now, None, "unpriced-model"),
            record(
                AgentId::ClaudeCode,
                midnight - Duration::milliseconds(1),
                Some(4.),
                "model",
            ),
            record(AgentId::Codex, now - Duration::days(8), Some(8.), "model"),
            record(
                AgentId::Codex,
                now + Duration::seconds(1),
                Some(16.),
                "model",
            ),
        ];
        let summary = PricingTable::default().aggregate_cost_summary(&records, HashMap::new(), now);
        let today = &summary.today_breakdown;
        assert_eq!(today.total_usd, 2.);
        assert_eq!(today.tokens.input_tokens, 10000);
        assert_eq!(today.projects_by_agent.len(), 1);
        let bands = &today.by_time[&AgentId::Codex];
        assert_eq!(bands.len(), 2);
        assert_eq!(bands["0"].cost_usd, 2.);
        assert_eq!(bands["0"].tokens, 5000);
        assert!(bands["2"].unpriced);
        assert_eq!(today.projects_by_agent[&AgentId::Codex][0].session_count, 2);
        assert!(today.by_agent[0].unpriced);
        assert!(today
            .by_model
            .iter()
            .any(|m| m.model == "unpriced-model" && m.unpriced));
        let week = &summary.last_7d_breakdown;
        assert_eq!(week.total_usd, 6.);
        assert_eq!(week.by_time[&AgentId::Codex]["2026-12-24"].tokens, 10000);
        assert_eq!(
            week.by_time[&AgentId::ClaudeCode]["2026-12-23"].cost_usd,
            4.
        );
        assert_eq!(week.projects_by_agent[&AgentId::ClaudeCode][0].cost_usd, 4.);
        assert!(!week.projects_by_agent[&AgentId::ClaudeCode][0].unpriced);
        assert_eq!(
            summary.last_30d_breakdown.projects_by_agent[&AgentId::Codex][0].cost_usd,
            10.
        );
        assert_eq!(summary.by_project.len(), 1);
        assert!(summary.by_project[0].unpriced);
        assert_eq!(summary.by_project[0].cost_usd, 14.);
        assert_eq!(summary.by_model, summary.last_30d_breakdown.by_model);
        let serialized = serde_json::to_value(&summary).unwrap();
        assert_eq!(
            serialized["today_breakdown"]["projects_by_agent"]["codex"][0]["unpriced"],
            true
        );
    }

    #[test]
    fn aggregates_time_range_breakdowns_for_today_7d_and_30d() {
        let table = PricingTable::with_builtin_defaults();
        let now = local_noon();

        let records = vec![
            // Today: WorkBuddy ($1.00, 100k tokens)
            UsageRecord {
                agent_id: AgentId::WorkBuddy,
                session_id: "wb-today".into(),
                cwd: "/repo/a".into(),
                project_name: "a".into(),
                model: Some("deepseek-v4".into()),
                tokens: TokenTotals {
                    input_tokens: 80_000,
                    output_tokens: 20_000,
                    ..Default::default()
                },
                reported_cost_usd: Some(1.00),
                cost_basis: CostBasis::ReportedByAgent,
                timestamp: now - Duration::hours(2),
            },
            // 3 days ago (in 7d & 30d, NOT today): Cursor ($2.50, 200k tokens)
            UsageRecord {
                agent_id: AgentId::Cursor,
                session_id: "cur-3d".into(),
                cwd: "/repo/b".into(),
                project_name: "b".into(),
                model: Some("claude-sonnet-4-6".into()),
                tokens: TokenTotals {
                    input_tokens: 150_000,
                    output_tokens: 50_000,
                    ..Default::default()
                },
                reported_cost_usd: Some(2.50),
                cost_basis: CostBasis::ReportedByAgent,
                timestamp: now - Duration::days(3),
            },
            // 15 days ago (in 30d ONLY): Kiro ($4.00, 300k tokens)
            UsageRecord {
                agent_id: AgentId::Kiro,
                session_id: "kiro-15d".into(),
                cwd: "/repo/c".into(),
                project_name: "c".into(),
                model: Some("claude-opus-4-6".into()),
                tokens: TokenTotals {
                    input_tokens: 250_000,
                    output_tokens: 50_000,
                    ..Default::default()
                },
                reported_cost_usd: Some(4.00),
                cost_basis: CostBasis::ReportedByAgent,
                timestamp: now - Duration::days(15),
            },
            // 45 days ago (outside 30d window): Codex ($9.99)
            UsageRecord {
                agent_id: AgentId::Codex,
                session_id: "codex-45d".into(),
                cwd: "/repo/d".into(),
                project_name: "d".into(),
                model: Some("gpt-5".into()),
                tokens: TokenTotals {
                    input_tokens: 500_000,
                    output_tokens: 100_000,
                    ..Default::default()
                },
                reported_cost_usd: Some(9.99),
                cost_basis: CostBasis::ReportedByAgent,
                timestamp: now - Duration::days(45),
            },
        ];

        let summary = table.aggregate_cost_summary(&records, HashMap::new(), now);

        // Today breakdown: only WorkBuddy
        assert!((summary.today_breakdown.total_usd - 1.00).abs() < 1e-6);
        assert_eq!(summary.today_breakdown.tokens.total_tokens(), 100_000);
        assert_eq!(summary.today_breakdown.by_agent.len(), 1);
        assert_eq!(
            summary.today_breakdown.by_agent[0].agent_id,
            AgentId::WorkBuddy
        );
        assert_eq!(summary.today_breakdown.by_agent[0].session_count, 1);
        assert_eq!(summary.today_breakdown.by_model.len(), 1);
        assert_eq!(summary.today_breakdown.by_model[0].model, "deepseek-v4");

        // Last 7d breakdown: Cursor ($2.50) + WorkBuddy ($1.00), sorted by cost desc
        assert!((summary.last_7d_breakdown.total_usd - 3.50).abs() < 1e-6);
        assert_eq!(summary.last_7d_breakdown.tokens.total_tokens(), 300_000);
        assert_eq!(summary.last_7d_breakdown.by_agent.len(), 2);
        assert_eq!(
            summary.last_7d_breakdown.by_agent[0].agent_id,
            AgentId::Cursor
        );
        assert_eq!(
            summary.last_7d_breakdown.by_agent[1].agent_id,
            AgentId::WorkBuddy
        );
        assert_eq!(summary.last_7d_breakdown.by_model.len(), 2);
        assert_eq!(
            summary.last_7d_breakdown.by_model[0].model,
            "claude-sonnet-4-6"
        );

        // Last 30d breakdown: Kiro ($4.00) + Cursor ($2.50) + WorkBuddy ($1.00), excludes 45d Codex
        assert!((summary.last_30d_breakdown.total_usd - 7.50).abs() < 1e-6);
        assert_eq!(summary.last_30d_breakdown.tokens.total_tokens(), 600_000);
        assert_eq!(summary.last_30d_breakdown.by_agent.len(), 3);
        assert_eq!(
            summary.last_30d_breakdown.by_agent[0].agent_id,
            AgentId::Kiro
        );
        assert_eq!(
            summary.last_30d_breakdown.by_agent[1].agent_id,
            AgentId::Cursor
        );
        assert_eq!(
            summary.last_30d_breakdown.by_agent[2].agent_id,
            AgentId::WorkBuddy
        );
        assert_eq!(summary.last_30d_breakdown.by_model.len(), 3);
        assert_eq!(
            summary.last_30d_breakdown.by_model[0].model,
            "claude-opus-4-6"
        );

        // Top-level summary fields match window totals for backward compatibility
        assert!((summary.today_usd - summary.today_breakdown.total_usd).abs() < 1e-6);
        assert!((summary.last_7d_usd - summary.last_7d_breakdown.total_usd).abs() < 1e-6);
        assert!((summary.last_30d_usd - summary.last_30d_breakdown.total_usd).abs() < 1e-6);
        assert_eq!(summary.today_tokens, summary.today_breakdown.tokens);
        assert_eq!(summary.last_7d_tokens, summary.last_7d_breakdown.tokens);
    }
}
