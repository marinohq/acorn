//! Unlocked vault handle, item sealing/opening, and vault lifecycle operations.

use std::fmt;

use core_domain::{ItemMeta, ItemPayload, VaultId};
use secrecy::{ExposeSecret, SecretBox, SecretString};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::crypto::{
    INFO_KEK, INFO_RECOVERY_KEK, INFO_SYNC_DEVICE, INFO_SYNC_MAC, SLOT_PASSWORD, SLOT_RECOVERY,
    WRAPPED_VK_LEN, aead_decrypt, aead_encrypt, derive_pk, device_aad, hex_24, hex_vec,
    hkdf_expand_32, item_aad, random_bytes, wrap_aad,
};
use crate::{KdfParams, RecoveryKey, VAULT_FORMAT_VERSION, VaultError, VaultHeader, WrappedKey};

/// An AEAD-encrypted vault item produced by [`UnlockedVault::seal`].
///
/// In serde (JSON), `nonce` and `ciphertext` are encoded as lowercase hexadecimal strings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedItem {
    /// Fresh 24-byte random XChaCha20-Poly1305 nonce (serialized as 48 lowercase hex chars).
    #[serde(with = "hex_24")]
    pub nonce: [u8; 24],
    /// Ciphertext + 16-byte Poly1305 authentication tag (serialized as lowercase hex).
    #[serde(with = "hex_vec")]
    pub ciphertext: Vec<u8>,
}

/// An unlocked vault holding the 32-byte Vault Key (`VK`) in memory.
///
/// Locking the vault is simply dropping `UnlockedVault`: the `VK` lives in a [`SecretBox`] and is
/// zeroized on drop. `UnlockedVault` intentionally does not implement `Clone` or `Copy`, and its
/// `Debug` output redacts the key.
pub struct UnlockedVault {
    vault_id: VaultId,
    vk: SecretBox<[u8; 32]>,
}

impl UnlockedVault {
    pub(crate) fn new(vault_id: VaultId, mut vk: [u8; 32]) -> Self {
        let boxed = SecretBox::new(Box::new(vk));
        vk.zeroize();
        Self {
            vault_id,
            vk: boxed,
        }
    }

    pub(crate) fn vk_bytes(&self) -> &[u8; 32] {
        self.vk.expose_secret()
    }

    /// Identifier of this unlocked vault.
    #[must_use]
    pub fn vault_id(&self) -> VaultId {
        self.vault_id
    }

    /// Key that authenticates the files of a sync folder.
    ///
    /// Derived from the vault key with HKDF-SHA256 (`"vault/sync-mac/v1"`), so only someone who
    /// can open the vault can write a file that other devices accept.
    ///
    /// # Errors
    /// Returns [`VaultError::KdfFailed`] if key derivation fails.
    pub fn sync_mac_key(&self) -> Result<Zeroizing<[u8; 32]>, VaultError> {
        hkdf_expand_32(self.vk_bytes(), INFO_SYNC_MAC)
    }

    /// Encrypt what the computer `device` says about itself in a sync folder.
    ///
    /// # Errors
    /// Returns [`VaultError::KdfFailed`], [`VaultError::RandomnessFailed`] or
    /// [`VaultError::EncryptionFailed`].
    pub fn seal_device(
        &self,
        device: &[u8; 16],
        sequence: u64,
        plaintext: &[u8],
    ) -> Result<SealedItem, VaultError> {
        let key = hkdf_expand_32(self.vk_bytes(), INFO_SYNC_DEVICE)?;
        let nonce = random_bytes::<24>()?;
        let aad = device_aad(self.vault_id, device, sequence);
        let ciphertext = aead_encrypt(&key, &nonce, &aad, plaintext)?;
        Ok(SealedItem { nonce, ciphertext })
    }

    /// The opposite of [`UnlockedVault::seal_device`].
    ///
    /// # Errors
    /// Returns [`VaultError::DecryptionFailed`] if it is from another vault, computer or time.
    pub fn open_device(
        &self,
        device: &[u8; 16],
        sequence: u64,
        sealed: &SealedItem,
    ) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        let key = hkdf_expand_32(self.vk_bytes(), INFO_SYNC_DEVICE)?;
        let aad = device_aad(self.vault_id, device, sequence);
        aead_decrypt(&key, &sealed.nonce, &aad, &sealed.ciphertext)
    }

    /// Encrypt and authenticate an [`ItemPayload`] under its [`ItemMeta`] AAD.
    ///
    /// Serialized plaintext JSON is held in a zeroizing buffer and cleared before returning.
    ///
    /// # Errors
    /// - [`VaultError::VaultIdMismatch`] if `meta.vault_id != self.vault_id()`
    /// - [`VaultError::Tombstone`] if `meta.deleted` is `true`
    /// - [`VaultError::ItemKindMismatch`] if `meta.kind != payload.kind()`
    /// - [`VaultError::InvalidPayload`] if JSON serialization fails
    /// - [`VaultError::RandomnessFailed`] or [`VaultError::EncryptionFailed`] on crypto error
    pub fn seal(&self, meta: &ItemMeta, payload: &ItemPayload) -> Result<SealedItem, VaultError> {
        self.check_meta(meta)?;
        if meta.kind != payload.kind() {
            return Err(VaultError::ItemKindMismatch);
        }
        let json = Zeroizing::new(payload.to_json()?);
        self.seal_bytes(meta, &json)
    }

    /// Decrypt, authenticate, and deserialize a [`SealedItem`] under its [`ItemMeta`] AAD.
    ///
    /// Decrypted plaintext JSON is held in a zeroizing buffer and cleared before returning.
    ///
    /// # Errors
    /// - [`VaultError::VaultIdMismatch`] if `meta.vault_id != self.vault_id()`
    /// - [`VaultError::Tombstone`] if `meta.deleted` is `true`
    /// - [`VaultError::DecryptionFailed`] if authentication fails (tampered data or AAD swap)
    /// - [`VaultError::InvalidPayload`] if decrypted JSON fails domain validation
    pub fn open(&self, meta: &ItemMeta, sealed: &SealedItem) -> Result<ItemPayload, VaultError> {
        let pt = self.open_bytes(meta, sealed)?;
        Ok(ItemPayload::from_json(meta.kind, &pt)?)
    }

    /// Low-level AEAD seal for raw bytes bound to `meta`'s AAD with a fresh random 24-byte nonce.
    ///
    /// # Errors
    /// Returns [`VaultError::VaultIdMismatch`], [`VaultError::Tombstone`],
    /// [`VaultError::RandomnessFailed`], or [`VaultError::EncryptionFailed`].
    pub fn seal_bytes(&self, meta: &ItemMeta, plaintext: &[u8]) -> Result<SealedItem, VaultError> {
        self.check_meta(meta)?;
        let nonce = random_bytes::<24>()?;
        let aad = item_aad(meta);
        let ciphertext = aead_encrypt(self.vk_bytes(), &nonce, &aad, plaintext)?;
        Ok(SealedItem { nonce, ciphertext })
    }

    /// Low-level AEAD open for raw bytes bound to `meta`'s AAD.
    ///
    /// # Errors
    /// Returns [`VaultError::VaultIdMismatch`], [`VaultError::Tombstone`], or
    /// [`VaultError::DecryptionFailed`].
    pub fn open_bytes(
        &self,
        meta: &ItemMeta,
        sealed: &SealedItem,
    ) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        self.check_meta(meta)?;
        let aad = item_aad(meta);
        aead_decrypt(self.vk_bytes(), &sealed.nonce, &aad, &sealed.ciphertext)
    }

    fn check_meta(&self, meta: &ItemMeta) -> Result<(), VaultError> {
        if meta.vault_id != self.vault_id {
            return Err(VaultError::VaultIdMismatch);
        }
        if meta.deleted {
            return Err(VaultError::Tombstone);
        }
        Ok(())
    }
}

impl fmt::Debug for UnlockedVault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnlockedVault")
            .field("vault_id", &self.vault_id)
            .field("vk", &"[REDACTED]")
            .finish()
    }
}

pub(crate) fn check_header_version(header: &VaultHeader) -> Result<(), VaultError> {
    if header.format_version != VAULT_FORMAT_VERSION {
        return Err(VaultError::UnsupportedFormatVersion(header.format_version));
    }
    Ok(())
}

pub(crate) fn wrap_vk(
    kek: &[u8; 32],
    vault_id: VaultId,
    slot_kind: u8,
    vk: &[u8; 32],
) -> Result<WrappedKey, VaultError> {
    let nonce = random_bytes::<24>()?;
    let aad = wrap_aad(vault_id, slot_kind);
    let ciphertext = aead_encrypt(kek, &nonce, &aad, vk)?;
    Ok(WrappedKey { nonce, ciphertext })
}

pub(crate) fn unwrap_vk(
    kek: &[u8; 32],
    vault_id: VaultId,
    slot_kind: u8,
    slot: &WrappedKey,
) -> Result<[u8; 32], VaultError> {
    if slot.ciphertext.len() != WRAPPED_VK_LEN {
        return Err(VaultError::DecryptionFailed);
    }
    let aad = wrap_aad(vault_id, slot_kind);
    let pt = aead_decrypt(kek, &slot.nonce, &aad, &slot.ciphertext)?;
    let arr: [u8; 32] = pt
        .as_slice()
        .try_into()
        .map_err(|_| VaultError::DecryptionFailed)?;
    Ok(arr)
}

/// Create a new Vault Format v1 header, unlocked vault handle, and one-time recovery key.
///
/// Generates a fresh 16-byte salt, 32-byte random Vault Key (`VK`), and 32-byte random
/// [`RecoveryKey`], wrapping `VK` into both the password slot and recovery slot.
///
/// # Errors
/// - [`VaultError::InvalidKdfParams`] if `params` violates the KDF floor or upper bounds
/// - [`VaultError::RandomnessFailed`], [`VaultError::KdfFailed`], or
///   [`VaultError::EncryptionFailed`] on crypto failure
pub fn create_vault(
    vault_id: VaultId,
    password: &SecretString,
    params: KdfParams,
) -> Result<(VaultHeader, UnlockedVault, RecoveryKey), VaultError> {
    params.validate()?;
    let salt = random_bytes::<16>()?;
    let vk = Zeroizing::new(random_bytes::<32>()?);
    let recovery_key = RecoveryKey::generate()?;

    let pk = derive_pk(password.expose_secret().as_bytes(), &salt, params)?;
    let kek = hkdf_expand_32(pk.as_ref(), INFO_KEK)?;
    let rk_kek = hkdf_expand_32(recovery_key.expose_bytes(), INFO_RECOVERY_KEK)?;

    let password_slot = wrap_vk(&kek, vault_id, SLOT_PASSWORD, &vk)?;
    let recovery_slot = wrap_vk(&rk_kek, vault_id, SLOT_RECOVERY, &vk)?;

    let header = VaultHeader {
        format_version: VAULT_FORMAT_VERSION,
        vault_id,
        kdf: params,
        salt,
        password_slot,
        recovery_slot: Some(recovery_slot),
        keychain_slot: None,
        password_revision: 0,
        recovery_revision: 0,
    };

    let unlocked = UnlockedVault::new(vault_id, *vk);
    Ok((header, unlocked, recovery_key))
}

/// Unlock a vault using the master password.
///
/// Validates the header format version and KDF parameter floor/bounds before running Argon2id.
/// Any authentication failure returns [`VaultError::WrongPassword`] with no extra detail.
///
/// # Errors
/// - [`VaultError::UnsupportedFormatVersion`] if `header.format_version != 1`
/// - [`VaultError::InvalidKdfParams`] if `header.kdf` is below the security floor or above DoS caps
/// - [`VaultError::WrongPassword`] if the password does not unwrap the vault key
pub fn unlock_with_password(
    header: &VaultHeader,
    password: &SecretString,
) -> Result<UnlockedVault, VaultError> {
    check_header_version(header)?;
    header.kdf.validate()?;

    let pk = derive_pk(
        password.expose_secret().as_bytes(),
        &header.salt,
        header.kdf,
    )?;
    let kek = hkdf_expand_32(pk.as_ref(), INFO_KEK)?;
    let vk = unwrap_vk(&kek, header.vault_id, SLOT_PASSWORD, &header.password_slot)
        .map_err(|_| VaultError::WrongPassword)?;

    Ok(UnlockedVault::new(header.vault_id, vk))
}

/// Unlock a vault using its [`RecoveryKey`].
///
/// # Errors
/// - [`VaultError::UnsupportedFormatVersion`] if `header.format_version != 1`
/// - [`VaultError::SlotMissing`] if `header.recovery_slot` is `None`
/// - [`VaultError::InvalidRecoveryKey`] if the recovery key does not unwrap the vault key
pub fn unlock_with_recovery(
    header: &VaultHeader,
    recovery_key: &RecoveryKey,
) -> Result<UnlockedVault, VaultError> {
    check_header_version(header)?;
    let slot = header
        .recovery_slot
        .as_ref()
        .ok_or(VaultError::SlotMissing)?;

    let rk_kek = hkdf_expand_32(recovery_key.expose_bytes(), INFO_RECOVERY_KEK)?;
    let vk = unwrap_vk(&rk_kek, header.vault_id, SLOT_RECOVERY, slot)
        .map_err(|_| VaultError::InvalidRecoveryKey)?;

    Ok(UnlockedVault::new(header.vault_id, vk))
}

/// Change the master password by rewrapping the existing Vault Key with a fresh salt and nonce.
///
/// Existing encrypted items, recovery slot, and keychain slot remain unchanged.
///
/// # Errors
/// - [`VaultError::UnsupportedFormatVersion`] if `header.format_version != 1`
/// - [`VaultError::VaultIdMismatch`] if `header.vault_id != vault.vault_id()`
/// - [`VaultError::InvalidKdfParams`] if `params` violates floor or DoS bounds
pub fn change_password(
    header: &VaultHeader,
    vault: &UnlockedVault,
    new_password: &SecretString,
    params: KdfParams,
) -> Result<VaultHeader, VaultError> {
    check_header_version(header)?;
    if header.vault_id != vault.vault_id() {
        return Err(VaultError::VaultIdMismatch);
    }
    params.validate()?;

    let new_salt = random_bytes::<16>()?;
    let pk = derive_pk(new_password.expose_secret().as_bytes(), &new_salt, params)?;
    let kek = hkdf_expand_32(pk.as_ref(), INFO_KEK)?;
    let password_slot = wrap_vk(&kek, vault.vault_id(), SLOT_PASSWORD, vault.vk_bytes())?;

    Ok(VaultHeader {
        format_version: header.format_version,
        vault_id: header.vault_id,
        kdf: params,
        salt: new_salt,
        password_slot,
        recovery_slot: header.recovery_slot.clone(),
        keychain_slot: header.keychain_slot.clone(),
        password_revision: header.password_revision.saturating_add(1),
        recovery_revision: header.recovery_revision,
    })
}

/// Generate a new [`RecoveryKey`] and replace the header's recovery slot (invalidating the old
/// recovery key).
///
/// # Errors
/// - [`VaultError::UnsupportedFormatVersion`] if `header.format_version != 1`
/// - [`VaultError::VaultIdMismatch`] if `header.vault_id != vault.vault_id()`
pub fn rotate_recovery_key(
    header: &VaultHeader,
    vault: &UnlockedVault,
) -> Result<(VaultHeader, RecoveryKey), VaultError> {
    check_header_version(header)?;
    if header.vault_id != vault.vault_id() {
        return Err(VaultError::VaultIdMismatch);
    }

    let new_rk = RecoveryKey::generate()?;
    let rk_kek = hkdf_expand_32(new_rk.expose_bytes(), INFO_RECOVERY_KEK)?;
    let recovery_slot = wrap_vk(&rk_kek, vault.vault_id(), SLOT_RECOVERY, vault.vk_bytes())?;

    let mut updated = header.clone();
    updated.recovery_slot = Some(recovery_slot);
    updated.recovery_revision = header.recovery_revision.saturating_add(1);
    Ok((updated, new_rk))
}

/// The shortest master password that a new vault or a change accepts.
pub const MIN_PASSWORD_CHARS: usize = 8;

/// Whether `password` may become a master password.
///
/// # Errors
/// [`VaultError::PasswordTooShort`].
pub fn check_new_password(password: &SecretString) -> Result<(), VaultError> {
    if password.expose_secret().chars().count() < MIN_PASSWORD_CHARS {
        return Err(VaultError::PasswordTooShort {
            min: MIN_PASSWORD_CHARS,
        });
    }
    Ok(())
}

/// Change the master password for whoever can prove that the vault is theirs: `current` is the
/// present master password or, for somebody who forgot it, the recovery key.
///
/// The new password is stretched with [`KdfParams::default`], so every app gives the same
/// strength. Nothing is stored: the caller replaces its header with the returned one.
///
/// # Errors
/// [`VaultError::WrongPassword`] if `current` is neither, [`VaultError::PasswordTooShort`].
pub fn replace_password(
    header: &VaultHeader,
    current: &SecretString,
    new: &SecretString,
) -> Result<VaultHeader, VaultError> {
    check_new_password(new)?;
    let vault = match unlock_with_password(header, current) {
        Err(VaultError::WrongPassword) => RecoveryKey::from_crockford(current.expose_secret())
            .and_then(|key| unlock_with_recovery(header, &key))
            .map_err(|_| VaultError::WrongPassword)?,
        other => other?,
    };
    change_password(header, &vault, new, KdfParams::default())
}

/// Replace the recovery key for whoever knows the master password. The old one stops working once
/// the caller has stored the returned header.
///
/// # Errors
/// [`VaultError::WrongPassword`].
pub fn renew_recovery_key(
    header: &VaultHeader,
    password: &SecretString,
) -> Result<(VaultHeader, RecoveryKey), VaultError> {
    let vault = unlock_with_password(header, password)?;
    rotate_recovery_key(header, &vault)
}
