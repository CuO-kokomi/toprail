use crate::PlatformError;

/// Scoped OS keyring namespace owned exclusively by Toprail.
///
/// Security invariant: Toprail ONLY reads and writes secrets inside `dev.toprail.app`
/// (e.g. user-entered BYOK Translator API keys). It NEVER reads third-party app credentials.
pub const KEYRING_SERVICE: &str = "dev.toprail.app";

pub fn get_secret(account: &str) -> Result<Option<String>, PlatformError> {
    let entry =
        keyring::Entry::new(KEYRING_SERVICE, account).map_err(|e| PlatformError::Keyring(e.to_string()))?;
    match entry.get_password() {
        Ok(secret) => Ok(Some(secret)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(PlatformError::Keyring(err.to_string())),
    }
}

pub fn set_secret(account: &str, value: &str) -> Result<(), PlatformError> {
    let entry =
        keyring::Entry::new(KEYRING_SERVICE, account).map_err(|e| PlatformError::Keyring(e.to_string()))?;
    if value.trim().is_empty() {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(PlatformError::Keyring(err.to_string())),
        }
    } else {
        entry
            .set_password(value)
            .map_err(|e| PlatformError::Keyring(e.to_string()))
    }
}
