use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::usage::TokenTotals;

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

/// Offline-capable pricing catalog that maps model IDs to API-equivalent USD costs.
///
/// Stage 2B can layer live LiteLLM JSON fetching + user `custom-pricing.json` overrides on top.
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
    /// Bundled offline baseline snapshot covering major Claude, OpenAI/Codex, and Gemini models.
    pub fn with_builtin_defaults() -> Self {
        let mut models = HashMap::new();

        // Anthropic Claude
        models.insert(
            "claude-opus-4-6".into(),
            ModelPrice {
                input_per_million: 15.0,
                output_per_million: 75.0,
                cache_read_per_million: 1.5,
                cache_write_per_million: 18.75,
                long_context_threshold: Some(200_000),
                long_context_multiplier: Some(2.0),
                max_context_tokens: Some(1_000_000),
            },
        );
        models.insert(
            "claude-sonnet-4-6".into(),
            ModelPrice {
                input_per_million: 3.0,
                output_per_million: 15.0,
                cache_read_per_million: 0.3,
                cache_write_per_million: 3.75,
                long_context_threshold: Some(200_000),
                long_context_multiplier: Some(2.0),
                max_context_tokens: Some(1_000_000),
            },
        );
        models.insert(
            "claude-haiku-4-5".into(),
            ModelPrice {
                input_per_million: 0.8,
                output_per_million: 4.0,
                cache_read_per_million: 0.08,
                cache_write_per_million: 1.0,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(200_000),
            },
        );

        // OpenAI / Codex
        models.insert(
            "gpt-5".into(),
            ModelPrice {
                input_per_million: 1.25,
                output_per_million: 10.0,
                cache_read_per_million: 0.125,
                cache_write_per_million: 1.25,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(400_000),
            },
        );
        models.insert(
            "o3".into(),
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

        // Google Gemini
        models.insert(
            "gemini-2.5-pro".into(),
            ModelPrice {
                input_per_million: 1.25,
                output_per_million: 10.0,
                cache_read_per_million: 0.31,
                cache_write_per_million: 1.25,
                long_context_threshold: Some(200_000),
                long_context_multiplier: Some(2.0),
                max_context_tokens: Some(1_000_000),
            },
        );
        models.insert(
            "gemini-2.5-flash".into(),
            ModelPrice {
                input_per_million: 0.15,
                output_per_million: 0.60,
                cache_read_per_million: 0.0375,
                cache_write_per_million: 0.15,
                long_context_threshold: None,
                long_context_multiplier: None,
                max_context_tokens: Some(1_000_000),
            },
        );

        Self {
            models,
            updated_at: None,
        }
    }

    /// Resolves exact or prefix-matched model pricing (strips provider prefixes like `anthropic/`).
    pub fn lookup(&self, model: &str) -> Option<&ModelPrice> {
        let normalized = model
            .trim()
            .to_ascii_lowercase();
        let stripped = normalized
            .rsplit('/')
            .next()
            .unwrap_or(&normalized);

        if let Some(price) = self.models.get(stripped) {
            return Some(price);
        }
        self.models
            .iter()
            .find(|(key, _)| stripped.starts_with(key.as_str()))
            .map(|(_, price)| price)
    }

    /// Computes API-equivalent USD cost for the given model and token breakdown.
    pub fn calculate_cost_usd(&self, model: &str, tokens: &TokenTotals) -> Option<f64> {
        let price = self.lookup(model)?;
        let context_size = tokens.input_tokens.saturating_add(tokens.cache_read_tokens);
        let mult = match (price.long_context_threshold, price.long_context_multiplier) {
            (Some(threshold), Some(m)) if context_size > threshold => m,
            _ => 1.0,
        };

        let input = (tokens.input_tokens as f64 / 1_000_000.0) * price.input_per_million * mult;
        let output = ((tokens.output_tokens.saturating_add(tokens.reasoning_tokens)) as f64
            / 1_000_000.0)
            * price.output_per_million
            * mult;
        let cache_read =
            (tokens.cache_read_tokens as f64 / 1_000_000.0) * price.cache_read_per_million * mult;
        let cache_write =
            (tokens.cache_write_tokens as f64 / 1_000_000.0) * price.cache_write_per_million * mult;

        Some(input + output + cache_read + cache_write)
    }
}
