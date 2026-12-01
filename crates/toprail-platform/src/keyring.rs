//! Scoped OS keyring wrapper strictly restricted to Toprail's own service namespace.
//!
//! Security invariant:
//! - Service identifier is hardcoded to [`KEYRING_SERVICE`] (`"dev.toprail.app"`).
//! - Toprail NEVER exposes arbitrary service lookups and NEVER reads credentials belonging to
//!   third-party apps (Claude, Google/Antigravity, Cursor, browser cookies, etc.).

use std::collections::HashMap;
use std::sync::Mutex;

use crate::PlatformError;

/// Hardcoded OS keyring service namespace owned exclusively by Toprail.
pub const KEYRING_SERVICE: &str = "dev.toprail.app";

/// Validates an account key inside Toprail's keyring namespace (e.g. `translator:openai`).
pub fn validate_account_key(account: &str) -> Result<&str, PlatformError> {
    let trimmed = account.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_' | '.'))
    {
        return Err(PlatformError::InvalidArgument {
            detail: "invalid_keyring_account_key".into(),
        });
    }
    Ok(trimmed)
}

/// Abstract secret storage trait enabling deterministic unit tests without touching the OS keychain.
pub trait SecretStore: Send + Sync {
    fn get(&self, account: &str) -> Result<Option<String>, PlatformError>;
    fn set(&self, account: &str, value: &str) -> Result<(), PlatformError>;
    fn delete(&self, account: &str) -> Result<(), PlatformError>;

    fn has(&self, account: &str) -> Result<bool, PlatformError> {
        Ok(self.get(account)?.is_some())
    }
}

/// Production OS keyring store backed by macOS Keychain / Windows Credential Manager / Linux Secret Service.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsKeyringStore;

impl SecretStore for OsKeyringStore {
    fn get(&self, account: &str) -> Result<Option<String>, PlatformError> {
        get_secret(account)
    }

    fn set(&self, account: &str, value: &str) -> Result<(), PlatformError> {
        set_secret(account, value)
    }

    fn delete(&self, account: &str) -> Result<(), PlatformError> {
        delete_secret(account)
    }
}

/// In-memory secret store for tests and ephemeral sessions.
#[derive(Debug, Default)]
pub struct InMemorySecretStore {
    entries: Mutex<HashMap<String, String>>,
}

impl InMemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for InMemorySecretStore {
    fn get(&self, account: &str) -> Result<Option<String>, PlatformError> {
        let key = validate_account_key(account)?;
        let guard = self.entries.lock().map_err(|_| PlatformError::Failed {
            detail: "secret_store_lock_poisoned".into(),
        })?;
        Ok(guard.get(key).cloned())
    }

    fn set(&self, account: &str, value: &str) -> Result<(), PlatformError> {
        let key = validate_account_key(account)?;
        if value.trim().is_empty() {
            return self.delete(key);
        }
        let mut guard = self.entries.lock().map_err(|_| PlatformError::Failed {
            detail: "secret_store_lock_poisoned".into(),
        })?;
        guard.insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), PlatformError> {
        let key = validate_account_key(account)?;
        let mut guard = self.entries.lock().map_err(|_| PlatformError::Failed {
            detail: "secret_store_lock_poisoned".into(),
        })?;
        guard.remove(key);
        Ok(())
    }
}

pub fn get_secret(account: &str) -> Result<Option<String>, PlatformError> {
    let key = validate_account_key(account)?;
    let entry = keyring::Entry::new(KEYRING_SERVICE, key)
        .map_err(|e| PlatformError::Keyring(e.to_string()))?;
    match entry.get_password() {
        Ok(secret) => Ok(Some(secret)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(PlatformError::Keyring(err.to_string())),
    }
}

pub fn set_secret(account: &str, value: &str) -> Result<(), PlatformError> {
    let key = validate_account_key(account)?;
    if value.trim().is_empty() {
        return delete_secret(key);
    }
    let entry = keyring::Entry::new(KEYRING_SERVICE, key)
        .map_err(|e| PlatformError::Keyring(e.to_string()))?;
    entry
        .set_password(value)
        .map_err(|e| PlatformError::Keyring(e.to_string()))
}

pub fn delete_secret(account: &str) -> Result<(), PlatformError> {
    let key = validate_account_key(account)?;
    let entry = keyring::Entry::new(KEYRING_SERVICE, key)
        .map_err(|e| PlatformError::Keyring(e.to_string()))?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(PlatformError::Keyring(err.to_string())),
    }
}

pub fn has_secret(account: &str) -> Result<bool, PlatformError> {
    Ok(get_secret(account)?.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_key_validation_rejects_unsafe_characters() {
        assert!(validate_account_key("translator:openai").is_ok());
        assert!(validate_account_key("translator.deepl_pro-1").is_ok());
        assert!(validate_account_key("").is_err());
        assert!(validate_account_key("../other").is_err());
        assert!(validate_account_key("bad key with spaces").is_err());
    }

    #[test]
    fn in_memory_store_round_trips_and_deletes_on_empty() {
        let store = InMemorySecretStore::new();
        assert!(!store.has("translator:openai").unwrap());
        store.set("translator:openai", "test-key-value").unwrap();
        assert_eq!(
            store.get("translator:openai").unwrap().as_deref(),
            Some("test-key-value")
        );
        // Setting empty/whitespace deletes the credential cleanly
        store.set("translator:openai", "   ").unwrap();
        assert_eq!(store.get("translator:openai").unwrap(), None);
    }
}
