use chrono::Utc;
use toprail_core::{ClipboardItem, ClipboardState, ScrubDecision, SecretRuleKind, SecretScrubber};
use uuid::Uuid;

/// Opt-in, privacy-guarded, memory-only clipboard ring buffer.
///
/// Always starts disabled (`enabled == false`) until the user explicitly opts in.
pub struct ClipboardWidgetService {
    state: ClipboardState,
    scrubber: SecretScrubber,
    max_items: usize,
}

impl Default for ClipboardWidgetService {
    fn default() -> Self {
        Self::new(30)
    }
}

impl ClipboardWidgetService {
    pub fn new(max_items: usize) -> Self {
        Self {
            state: ClipboardState::default(),
            scrubber: SecretScrubber::new(),
            max_items,
        }
    }

    pub fn state(&self) -> &ClipboardState {
        &self.state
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

    /// Ingests newly observed clipboard text after OS concealed-content checks.
    pub fn ingest(&mut self, text: String, os_concealed: bool) -> bool {
        if !self.state.enabled || self.state.paused || text.trim().is_empty() {
            return false;
        }
        if os_concealed {
            self.record_skip(SecretRuleKind::OsConcealedMarker);
            return false;
        }
        if let ScrubDecision::DropSecret { rule } = self.scrubber.inspect(&text) {
            self.record_skip(rule);
            return false;
        }
        if self.state.items.first().is_some_and(|i| i.text == text) {
            return false;
        }

        let preview = text
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(80)
            .collect::<String>();
        let item = ClipboardItem {
            id: Uuid::new_v4().to_string(),
            char_count: text.chars().count(),
            preview,
            text,
            pinned: false,
            copied_at: Utc::now(),
        };
        self.state.items.insert(0, item);
        self.trim();
        true
    }

    pub fn clear_all(&mut self) {
        self.state.items.clear();
    }

    fn clear_unpinned(&mut self) {
        self.state.items.retain(|i| i.pinned);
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
