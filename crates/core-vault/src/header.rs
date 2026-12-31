//! Plaintext vault header and wrapped-key slots (Vault Format v1).

use core_domain::VaultId;
use serde::{Deserialize, Serialize};

use crate::crypto::{hex_16, hex_24, hex_vec};
use crate::{KdfParams, VaultError};

/// Current Vault Format version.
pub const VAULT_FORMAT_VERSION: u16 = 1;

/// An XChaCha20-Poly1305 wrapped vault key slot.
///
/// In serde (JSON), `nonce` and `ciphertext` are encoded as lowercase hexadecimal strings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrappedKey {
    /// 24-byte random XChaCha20-Poly1305 nonce (serialized as 48 lowercase hex chars).
    #[serde(with = "hex_24")]
    pub nonce: [u8; 24],
    /// Ciphertext + 16-byte Poly1305 tag (48 bytes for a 32-byte VK, serialized as lowercase hex).
    #[serde(with = "hex_vec")]
    pub ciphertext: Vec<u8>,
}

/// Plaintext vault header stored alongside encrypted items by `core-store`.
///
/// Contains no secrets. In serde (JSON), `salt` and slot byte fields are encoded as lowercase
/// hexadecimal strings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultHeader {
    /// Must equal [`VAULT_FORMAT_VERSION`] (`1`).
    pub format_version: u16,
    /// Stable vault identifier, bound into every key-wrap and item AAD.
    pub vault_id: VaultId,
    /// Argon2id parameters used for `password_slot`.
    pub kdf: KdfParams,
    /// 16-byte random Argon2id salt (serialized as 32 lowercase hex chars).
    #[serde(with = "hex_16")]
    pub salt: [u8; 16],
    /// Vault key wrapped with the master-password-derived KEK (`slot_kind = 1`).
    pub password_slot: WrappedKey,
    /// Optional vault key wrapped with the recovery-key-derived KEK (`slot_kind = 2`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_slot: Option<WrappedKey>,
    /// Optional vault key wrapped with the OS-keychain device key (`slot_kind = 3`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keychain_slot: Option<WrappedKey>,
    /// How often the master password was changed. Left out while it is 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub password_revision: u64,
    /// How often the recovery key was renewed. Left out while it is 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub recovery_revision: u64,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde wants a reference
fn is_zero(n: &u64) -> bool {
    *n == 0
}

impl VaultHeader {
    /// This device's header after hearing of another device's: the newer password and the newer
    /// recovery key, each on its own. If both were changed on both sides at the same time, every
    /// device picks the same one. The keychain slot always stays this device's own.
    ///
    /// Says nothing about whether `other` is genuine: check its signature first.
    ///
    /// # Errors
    /// [`VaultError::VaultIdMismatch`], or an unsupported format or key stretching in `other`.
    pub fn merged(&self, other: &Self) -> Result<Self, VaultError> {
        if self.vault_id != other.vault_id {
            return Err(VaultError::VaultIdMismatch);
        }
        if other.format_version != self.format_version {
            return Err(VaultError::UnsupportedFormatVersion(other.format_version));
        }
        other.kdf.validate()?;
        let mut merged = self.clone();
        let password = |h: &Self| (h.password_revision, order(&h.password_slot));
        if password(other) > password(self) {
            merged.kdf = other.kdf;
            merged.salt = other.salt;
            merged.password_slot = other.password_slot.clone();
            merged.password_revision = other.password_revision;
        }
        let recovery = |h: &Self| (h.recovery_revision, h.recovery_slot.as_ref().map(order));
        if recovery(other) > recovery(self) {
            merged.recovery_slot = other.recovery_slot.clone();
            merged.recovery_revision = other.recovery_revision;
        }
        Ok(merged)
    }
}

/// Any fixed order will do, as long as it is the same on every device.
fn order(slot: &WrappedKey) -> ([u8; 24], Vec<u8>) {
    (slot.nonce, slot.ciphertext.clone())
}
