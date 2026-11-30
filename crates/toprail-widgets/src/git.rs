use std::path::Path;

use toprail_core::{CoreError, GitStatusSnapshot};

/// Git status companion auto-synced to the dominant active agent session's `cwd`.
#[derive(Debug, Default)]
pub struct GitWidgetService {
    pinned_dir: Option<String>,
}

impl GitWidgetService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pin_directory(&mut self, dir: Option<String>) {
        self.pinned_dir = dir;
    }

    pub fn pinned_directory(&self) -> Option<&str> {
        self.pinned_dir.as_deref()
    }

    pub async fn inspect(&self, dir: &Path) -> Result<GitStatusSnapshot, CoreError> {
        let _ = dir;
        Ok(GitStatusSnapshot::default())
    }
}
