//! Error types for `core-vault`.
//!
//! No error variant ever includes secret material, passwords, or raw plaintext.

use core_domain::ValidationError;
use thiserror::Error;

/// Errors returned by vault cryptographic, lifecycle, keychain, and backup operations.
#[derive(Debug, Error)]
pub enum VaultError {
    /// Master password failed to unwrap the vault key.
    #[error("wrong master password")]
    WrongPassword,

    /// A new master password is shorter than [`crate::MIN_PASSWORD_CHARS`].
    #[error("the master password needs at least {min} characters")]
    PasswordTooShort { min: usize },

    /// Recovery key failed to parse or unwrap the vault key.
    #[error("invalid recovery key")]
    InvalidRecoveryKey,

    /// Vault header declares an unsupported format version.
    #[error("unsupported vault format version: {0}")]
    UnsupportedFormatVersion(u16),

    /// KDF parameters violate the enforced security floor or DoS upper bounds.
    #[error("invalid KDF parameters: {0}")]
    InvalidKdfParams(&'static str),

    /// Requested unlock slot (recovery or keychain) is not present in the vault header.
    #[error("unlock slot is not configured for this vault")]
    SlotMissing,

    /// Item metadata references a different vault than the unlocked vault.
    #[error("item vault_id does not match the unlocked vault")]
    VaultIdMismatch,

    /// Item metadata kind does not match the payload variant being sealed.
    #[error("item metadata kind does not match payload kind")]
    ItemKindMismatch,

    /// Tombstones (`deleted == true`) have no encrypted payload and cannot be sealed or opened.
    #[error("tombstone items cannot be sealed or opened")]
    Tombstone,

    /// Authenticated decryption failed (wrong key, tampered ciphertext, or mismatched AAD).
    #[error("decryption failed")]
    DecryptionFailed,

    /// Authenticated encryption failed.
    #[error("encryption failed")]
    EncryptionFailed,

    /// Decrypted or supplied item payload failed domain validation or JSON parsing.
    #[error("invalid item payload: {0}")]
    InvalidPayload(#[from] ValidationError),

    /// Operating system CSPRNG failed to supply random bytes.
    #[error("OS random number generator failed")]
    RandomnessFailed,

    /// Key derivation failed internally.
    #[error("key derivation failed")]
    KdfFailed,

    /// Keychain backend error (never contains secret material).
    #[error("keychain error: {0}")]
    Keychain(String),

    /// No device key exists in the keychain for this vault.
    #[error("keychain entry not found for vault")]
    KeychainEntryMissing,

    /// Backup passphrase is empty or whitespace-only.
    #[error("backup passphrase must not be empty or blank")]
    EmptyPassphrase,

    /// A new backup would be easier to open than the vault: whoever has the file can try
    /// passphrases without end.
    #[error("the backup passphrase needs at least {min} characters")]
    PassphraseTooShort {
        /// Fewest characters.
        min: usize,
    },

    /// Backup input or decrypted payload exceeded the maximum allowed size.
    #[error("backup exceeds maximum allowed size of {max} bytes")]
    BackupTooLarge { max: usize },

    /// Backup envelope or JSON schema is invalid or unsupported.
    #[error("invalid backup format: {0}")]
    BackupFormat(String),

    /// Encrypted backup failed to decrypt (wrong passphrase or corrupted/tampered data).
    #[error("failed to decrypt backup")]
    BackupDecryptFailed,

    /// Encrypted backup failed during encryption.
    #[error("failed to encrypt backup")]
    BackupEncryptFailed,
}
