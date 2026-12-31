//! Vault cryptography: Argon2id KDF, HKDF-SHA256 derivation, XChaCha20-Poly1305 AEAD wrapping
//! and item AEAD, recovery keys, OS keychain unlock, auto-lock state machine, and `age`-encrypted
//! vault backups (Vault Format v1).
//!
//! No `unsafe` code, no UI or Tauri dependencies, and no secret material in `Debug` output, logs,
//! or error messages.

mod autolock;
pub mod backup;
mod crypto;
mod error;
mod header;
mod kdf;
mod keychain;
mod recovery;
mod vault;

pub use autolock::AutoLock;
pub use error::VaultError;
pub use header::{VAULT_FORMAT_VERSION, VaultHeader, WrappedKey};
pub use kdf::{
    DEFAULT_M_KIB, DEFAULT_P_COST, DEFAULT_T_COST, KdfParams, MAX_M_KIB, MAX_P_COST, MAX_T_COST,
    MIN_M_KIB, MIN_P_COST, MIN_T_COST, calibrate,
};
#[cfg(feature = "os-keychain")]
pub use keychain::OsKeychain;
pub use keychain::{
    InMemoryKeychain, KeychainStore, disable_keychain_unlock, enable_keychain_unlock,
    unlock_with_keychain,
};
pub use recovery::RecoveryKey;
pub use vault::{
    MIN_PASSWORD_CHARS, SealedItem, UnlockedVault, change_password, check_new_password,
    create_vault, renew_recovery_key, replace_password, rotate_recovery_key, unlock_with_password,
    unlock_with_recovery,
};
