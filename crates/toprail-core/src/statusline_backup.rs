//! Shared backup store for a user's original agent `statusLine` command.
//!
//! Both the desktop app adapters (`toprail-adapters`) and the standalone CLI
//! (`toprail-hook-cli`) install, uninstall, and execute the statusline bridge. They MUST
//! agree on one file: `<config_dir>/original_statusline.json`, keyed by
//! `AgentId::as_str()` (`claude_code`, `antigravity`, ...).
//!
//! Legacy adapters wrote per-agent files under `<config_dir>/backups/` while the
//! statusline CLI only read `original_statusline.json`, so an app-side auto-install left
//! the passthrough command empty. The legacy files are still read (and cleaned up on
//! uninstall) for backward compatibility.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const ORIGINAL_STATUSLINE_FILENAME: &str = "original_statusline.json";

/// Stored backup of a user's original `statusLine` config so the Toprail statusline
/// proxy can forward telemetry AND transparently pipe exact stdin bytes to the original
/// command (e.g. `claude-hud`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct SavedStatuslineEntry {
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_config: Option<Value>,
}

impl SavedStatuslineEntry {
    /// Builds an entry from the raw `statusLine` value found in an agent's settings.
    /// `None` or `Value::Null` means the agent had no `statusLine` before Toprail.
    pub fn from_original_config(original: Option<Value>) -> Self {
        let command = original
            .as_ref()
            .and_then(|v| v.get("command"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        Self {
            command,
            raw_config: Some(original.unwrap_or(Value::Null)),
        }
    }

    /// Exact `statusLine` value to restore, or `None` if the key should be removed.
    pub fn restored_config(&self) -> Option<Value> {
        match &self.raw_config {
            Some(Value::Null) => None,
            Some(value) => Some(value.clone()),
            None if self.command.trim().is_empty() => None,
            None => Some(json!({ "type": "command", "command": self.command })),
        }
    }
}

pub fn original_statusline_path(config_dir: &Path) -> PathBuf {
    config_dir.join(ORIGINAL_STATUSLINE_FILENAME)
}

pub fn load_saved_statusline_map(config_dir: &Path) -> HashMap<String, SavedStatuslineEntry> {
    fs::read(original_statusline_path(config_dir))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save_saved_statusline_map(
    config_dir: &Path,
    map: &HashMap<String, SavedStatuslineEntry>,
) -> std::io::Result<()> {
    fs::create_dir_all(config_dir)?;
    let path = original_statusline_path(config_dir);
    let tmp = config_dir.join(format!(
        ".{ORIGINAL_STATUSLINE_FILENAME}.{}.tmp",
        std::process::id()
    ));
    let data = serde_json::to_vec_pretty(map)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    fs::write(&tmp, &data)?;
    #[cfg(windows)]
    {
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
    }
    fs::rename(&tmp, &path)?;
    Ok(())
}

/// Legacy per-agent backup written by older desktop-app adapters.
pub fn legacy_statusline_backup_path(config_dir: &Path, agent_key: &str) -> PathBuf {
    config_dir
        .join("backups")
        .join(format!("{agent_key}-statusline-original.json"))
}

fn load_legacy_entry(config_dir: &Path, agent_key: &str) -> Option<SavedStatuslineEntry> {
    let raw = fs::read_to_string(legacy_statusline_backup_path(config_dir, agent_key)).ok()?;
    let value: Value = serde_json::from_str(&raw).ok()?;
    match value {
        Value::Null => Some(SavedStatuslineEntry {
            command: String::new(),
            raw_config: Some(Value::Null),
        }),
        Value::Object(ref obj) => {
            let command = obj
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            Some(SavedStatuslineEntry {
                command,
                raw_config: Some(value),
            })
        }
        _ => None,
    }
}

/// Persists the original `statusLine` config for `agent_key` in the shared map.
pub fn store_saved_statusline(
    config_dir: &Path,
    agent_key: &str,
    original: Option<Value>,
) -> std::io::Result<()> {
    let mut map = load_saved_statusline_map(config_dir);
    map.insert(
        agent_key.to_string(),
        SavedStatuslineEntry::from_original_config(original),
    );
    save_saved_statusline_map(config_dir, &map)
}

/// Loads the saved entry from the shared map, falling back to legacy per-agent backups.
pub fn load_saved_statusline_entry(
    config_dir: &Path,
    agent_key: &str,
) -> Option<SavedStatuslineEntry> {
    let map = load_saved_statusline_map(config_dir);
    map.get(agent_key)
        .cloned()
        .or_else(|| load_legacy_entry(config_dir, agent_key))
}

/// Removes the saved entry (map + legacy file) and returns the restored original config.
pub fn remove_saved_statusline_entry(
    config_dir: &Path,
    agent_key: &str,
) -> Option<SavedStatuslineEntry> {
    let mut map = load_saved_statusline_map(config_dir);
    let from_map = map.remove(agent_key);
    if from_map.is_some() {
        let _ = save_saved_statusline_map(config_dir, &map);
    }
    let legacy_path = legacy_statusline_backup_path(config_dir, agent_key);
    let from_legacy = if legacy_path.is_file() {
        let entry = load_legacy_entry(config_dir, agent_key);
        let _ = fs::remove_file(&legacy_path);
        entry
    } else {
        None
    };
    from_map.or(from_legacy)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "toprail-sl-backup-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn shared_map_roundtrips_and_preserves_raw_config() {
        let dir = temp_dir("roundtrip");
        let original = json!({
            "type": "command",
            "command": "claude-hud --compact",
            "padding": 1
        });
        store_saved_statusline(&dir, "claude_code", Some(original.clone())).unwrap();

        let map = load_saved_statusline_map(&dir);
        assert_eq!(map["claude_code"].command, "claude-hud --compact");
        assert_eq!(map["claude_code"].raw_config.as_ref(), Some(&original));

        let removed = remove_saved_statusline_entry(&dir, "claude_code").unwrap();
        assert_eq!(removed.restored_config(), Some(original));
        assert!(!load_saved_statusline_map(&dir).contains_key("claude_code"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_backup_is_read_and_cleaned_up_on_removal() {
        let dir = temp_dir("legacy");
        let legacy_path = legacy_statusline_backup_path(&dir, "claude_code");
        fs::create_dir_all(legacy_path.parent().unwrap()).unwrap();
        fs::write(
            &legacy_path,
            serde_json::to_string_pretty(&json!({
                "type": "command",
                "command": "/Users/me/.claude/hooks/notch-statusline.sh"
            }))
            .unwrap(),
        )
        .unwrap();

        let entry = load_saved_statusline_entry(&dir, "claude_code").unwrap();
        assert_eq!(entry.command, "/Users/me/.claude/hooks/notch-statusline.sh");

        let removed = remove_saved_statusline_entry(&dir, "claude_code").unwrap();
        assert_eq!(
            removed.command,
            "/Users/me/.claude/hooks/notch-statusline.sh"
        );
        assert!(!legacy_path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn null_original_config_restores_to_none() {
        let dir = temp_dir("null");
        store_saved_statusline(&dir, "claude_code", None).unwrap();
        let entry = load_saved_statusline_entry(&dir, "claude_code").unwrap();
        assert_eq!(entry.command, "");
        assert_eq!(entry.restored_config(), None);
        let _ = fs::remove_dir_all(&dir);
    }
}
