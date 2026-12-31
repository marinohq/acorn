//! OS keychain unlock slot (`slot_kind = 3`) and pluggable [`KeychainStore`] trait.

use std::collections::HashMap;
use std::sync::Mutex;

use core_domain::VaultId;
use secrecy::{ExposeSecret, SecretBox};
use zeroize::Zeroizing;

use crate::crypto::{INFO_KEYCHAIN_KEK, SLOT_KEYCHAIN, hkdf_expand_32, random_bytes};
use crate::vault::{check_header_version, unwrap_vk, wrap_vk};
use crate::{UnlockedVault, VaultError, VaultHeader};

/// Storage backend for per-vault 32-byte device keys used by keychain unlock.
pub trait KeychainStore {
    /// Store or overwrite the 32-byte device key for `vault_id`.
    ///
    /// # Errors
    /// Returns [`VaultError::Keychain`] if the underlying store fails.
    fn put(&self, vault_id: VaultId, secret: &SecretBox<[u8; 32]>) -> Result<(), VaultError>;

    /// Retrieve the 32-byte device key for `vault_id`, or `Ok(None)` if not present.
    ///
    /// # Errors
    /// Returns [`VaultError::Keychain`] if the underlying store fails or holds corrupted data.
    fn get(&self, vault_id: VaultId) -> Result<Option<SecretBox<[u8; 32]>>, VaultError>;

    /// Delete the device key for `vault_id` (no-op if already absent).
    ///
    /// # Errors
    /// Returns [`VaultError::Keychain`] if the underlying store fails.
    fn delete(&self, vault_id: VaultId) -> Result<(), VaultError>;
}

/// In-memory [`KeychainStore`] for headless tests.
#[derive(Default)]
pub struct InMemoryKeychain {
    entries: Mutex<HashMap<VaultId, SecretBox<[u8; 32]>>>,
}

impl InMemoryKeychain {
    /// Create an empty in-memory keychain store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl KeychainStore for InMemoryKeychain {
    fn put(&self, vault_id: VaultId, secret: &SecretBox<[u8; 32]>) -> Result<(), VaultError> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| VaultError::Keychain("in-memory keychain lock poisoned".into()))?;
        let copy = SecretBox::new(Box::new(*secret.expose_secret()));
        guard.insert(vault_id, copy);
        Ok(())
    }

    fn get(&self, vault_id: VaultId) -> Result<Option<SecretBox<[u8; 32]>>, VaultError> {
        let guard = self
            .entries
            .lock()
            .map_err(|_| VaultError::Keychain("in-memory keychain lock poisoned".into()))?;
        Ok(guard
            .get(&vault_id)
            .map(|s| SecretBox::new(Box::new(*s.expose_secret()))))
    }

    fn delete(&self, vault_id: VaultId) -> Result<(), VaultError> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| VaultError::Keychain("in-memory keychain lock poisoned".into()))?;
        guard.remove(&vault_id);
        Ok(())
    }
}

/// OS-native keychain store backed by `keyring 4.2` (Secret Service via zbus on Linux, Keychain
/// Services on macOS, Credential Manager on Windows).
///
/// Gated behind the `os-keychain` cargo feature so headless CI environments do not require D-Bus.
#[cfg(feature = "os-keychain")]
pub struct OsKeychain {
    service: String,
}

#[cfg(feature = "os-keychain")]
impl OsKeychain {
    /// Default OS keychain service name.
    pub const DEFAULT_SERVICE: &'static str = "acorn-vault";

    /// Create an OS keychain store scoped to `service`.
    #[must_use]
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, vault_id: VaultId) -> Result<keyring::Entry, VaultError> {
        let user = vault_id.to_string();
        keyring::Entry::new(&self.service, &user)
            .map_err(|e| VaultError::Keychain(format!("keyring init failed: {e}")))
    }
}

#[cfg(feature = "os-keychain")]
impl Default for OsKeychain {
    fn default() -> Self {
        Self::new(Self::DEFAULT_SERVICE)
    }
}

#[cfg(feature = "os-keychain")]
impl KeychainStore for OsKeychain {
    fn put(&self, vault_id: VaultId, secret: &SecretBox<[u8; 32]>) -> Result<(), VaultError> {
        let entry = self.entry(vault_id)?;
        entry
            .set_secret(secret.expose_secret())
            .map_err(|e| VaultError::Keychain(format!("keyring store failed: {e}")))
    }

    fn get(&self, vault_id: VaultId) -> Result<Option<SecretBox<[u8; 32]>>, VaultError> {
        let entry = self.entry(vault_id)?;
        match entry.get_secret() {
            Ok(raw) => {
                let raw = Zeroizing::new(raw);
                let arr: [u8; 32] = raw.as_slice().try_into().map_err(|_| {
                    VaultError::Keychain("keychain entry has unexpected length".into())
                })?;
                Ok(Some(SecretBox::new(Box::new(arr))))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(VaultError::Keychain(format!("keyring lookup failed: {e}"))),
        }
    }

    fn delete(&self, vault_id: VaultId) -> Result<(), VaultError> {
        let entry = self.entry(vault_id)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(VaultError::Keychain(format!("keyring delete failed: {e}"))),
        }
    }
}

/// Enable keychain unlock for a vault.
///
/// Generates a random 32-byte device key, stores it in `store`, derives a keychain KEK via
/// HKDF-SHA256 (`"vault/keychain-kek/v1"`), and wraps the vault key into `header.keychain_slot`
/// (`slot_kind = 3`).
///
/// # Errors
/// - [`VaultError::UnsupportedFormatVersion`] if `header.format_version != 1`
/// - [`VaultError::VaultIdMismatch`] if `header.vault_id != vault.vault_id()`
/// - [`VaultError::Keychain`] if storing the device key fails
pub fn enable_keychain_unlock(
    header: &VaultHeader,
    vault: &UnlockedVault,
    store: &dyn KeychainStore,
) -> Result<VaultHeader, VaultError> {
    check_header_version(header)?;
    if header.vault_id != vault.vault_id() {
        return Err(VaultError::VaultIdMismatch);
    }

    let raw_key = Zeroizing::new(random_bytes::<32>()?);
    let device_key = SecretBox::new(Box::new(*raw_key));
    store.put(vault.vault_id(), &device_key)?;

    let kc_kek = hkdf_expand_32(device_key.expose_secret(), INFO_KEYCHAIN_KEK)?;
    let keychain_slot = wrap_vk(&kc_kek, vault.vault_id(), SLOT_KEYCHAIN, vault.vk_bytes())?;

    let mut updated = header.clone();
    updated.keychain_slot = Some(keychain_slot);
    Ok(updated)
}

/// Unlock a vault using the device key stored in `store`.
///
/// # Errors
/// - [`VaultError::UnsupportedFormatVersion`] if `header.format_version != 1`
/// - [`VaultError::SlotMissing`] if `header.keychain_slot` is `None`
/// - [`VaultError::KeychainEntryMissing`] if `store` has no entry for `header.vault_id`
/// - [`VaultError::DecryptionFailed`] if the stored device key cannot unwrap `keychain_slot`
pub fn unlock_with_keychain(
    header: &VaultHeader,
    store: &dyn KeychainStore,
) -> Result<UnlockedVault, VaultError> {
    check_header_version(header)?;
    let slot = header
        .keychain_slot
        .as_ref()
        .ok_or(VaultError::SlotMissing)?;

    let device_key = store
        .get(header.vault_id)?
        .ok_or(VaultError::KeychainEntryMissing)?;
    let kc_kek = hkdf_expand_32(device_key.expose_secret(), INFO_KEYCHAIN_KEK)?;
    let vk = unwrap_vk(&kc_kek, header.vault_id, SLOT_KEYCHAIN, slot)?;

    Ok(UnlockedVault::new(header.vault_id, vk))
}

/// Disable keychain unlock: removes the device key from `store` and clears `header.keychain_slot`.
///
/// # Errors
/// - [`VaultError::UnsupportedFormatVersion`] if `header.format_version != 1`
/// - [`VaultError::Keychain`] if deleting from `store` fails
pub fn disable_keychain_unlock(
    header: &VaultHeader,
    store: &dyn KeychainStore,
) -> Result<VaultHeader, VaultError> {
    check_header_version(header)?;
    store.delete(header.vault_id)?;

    let mut updated = header.clone();
    updated.keychain_slot = None;
    Ok(updated)
}
