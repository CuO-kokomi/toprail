use std::collections::HashMap;
use std::sync::Arc;

use toprail_core::{AgentAdapter, AgentDescriptor, AgentId};

use crate::antigravity::AntigravityAdapter;
use crate::claude_code::ClaudeCodeAdapter;
use crate::codex::CodexAdapter;
use crate::gemini_cli::GeminiCliAdapter;
use crate::opencode::OpenCodeAdapter;

/// Central registry holding all active [`AgentAdapter`] implementations equally.
#[derive(Default)]
pub struct AdapterRegistry {
    adapters: HashMap<AgentId, Arc<dyn AgentAdapter>>,
    order: Vec<AgentId>,
}

impl AdapterRegistry {
    /// Builds the default registry with the 5 primary v0.1 adapters in equal parity.
    pub fn with_defaults() -> Self {
        let mut reg = Self::default();
        reg.register(Arc::new(ClaudeCodeAdapter::new()));
        reg.register(Arc::new(CodexAdapter::new()));
        reg.register(Arc::new(OpenCodeAdapter::new()));
        reg.register(Arc::new(GeminiCliAdapter::new()));
        reg.register(Arc::new(AntigravityAdapter::new()));
        reg
    }

    pub fn register(&mut self, adapter: Arc<dyn AgentAdapter>) {
        let id = adapter.id();
        if !self.adapters.contains_key(&id) {
            self.order.push(id.clone());
        }
        self.adapters.insert(id, adapter);
    }

    pub fn get(&self, id: &AgentId) -> Option<Arc<dyn AgentAdapter>> {
        self.adapters.get(id).cloned()
    }

    pub fn all(&self) -> Vec<Arc<dyn AgentAdapter>> {
        self.order
            .iter()
            .filter_map(|id| self.adapters.get(id).cloned())
            .collect()
    }

    pub fn descriptors(&self) -> Vec<AgentDescriptor> {
        self.all().into_iter().map(|a| a.descriptor()).collect()
    }
}
