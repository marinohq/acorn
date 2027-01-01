//! Encrypted (`age` scrypt passphrase) and explicitly-confirmed plaintext vault backups.

use std::io::{Read, Write};

use core_domain::{ItemMeta, ItemPayload, VaultInfo};
use secrecy::{ExposeSecret, SecretString};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::value::RawValue;
use zeroize::Zeroizing;

use crate::{MIN_PASSWORD_CHARS, VaultError};

/// Maximum accepted backup size (both encrypted input and decrypted plaintext): 64 MiB.
pub const MAX_BACKUP_BYTES: usize = 64 * 1024 * 1024;

/// Format tag inside the versioned backup JSON document.
pub const BACKUP_FORMAT: &str = "acorn-backup";

/// Current backup JSON schema version.
pub const BACKUP_VERSION: u16 = 1;

/// Explicit confirmation token required to call [`export_plaintext`].
///
/// Plaintext backups write all vault secrets unencrypted and must never happen silently or as a
/// fallback when a passphrase is empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaintextExportConfirmation {
    /// Caller has obtained explicit user confirmation to write secrets in plaintext.
    IUnderstandThisWritesSecretsInPlaintext,
}

#[derive(Serialize)]
struct BackupDocumentRef<'a> {
    format: &'static str,
    version: u16,
    vault: &'a VaultInfo,
    items: Vec<BackupItemRef<'a>>,
}

struct BackupItemRef<'a> {
    meta: &'a ItemMeta,
    payload: &'a ItemPayload,
}

impl Serialize for BackupItemRef<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut s = serializer.serialize_struct("BackupItem", 2)?;
        s.serialize_field("meta", self.meta)?;
        match self.payload {
            ItemPayload::Host(v) => s.serialize_field("payload", v)?,
            ItemPayload::Credential(v) => s.serialize_field("payload", v)?,
            ItemPayload::Group(v) => s.serialize_field("payload", v)?,
            ItemPayload::KnownHost(v) => s.serialize_field("payload", v)?,
            ItemPayload::Snippet(v) => s.serialize_field("payload", v)?,
            ItemPayload::Tunnel(v) => s.serialize_field("payload", v)?,
        }
        s.end()
    }
}

#[derive(Deserialize)]
struct BackupDocumentDe<'a> {
    format: String,
    version: u16,
    vault: VaultInfo,
    #[serde(borrow)]
    items: Vec<BackupItemDe<'a>>,
}

#[derive(Deserialize)]
struct BackupItemDe<'a> {
    meta: ItemMeta,
    #[serde(borrow)]
    payload: &'a RawValue,
}

fn check_passphrase(passphrase: &SecretString) -> Result<(), VaultError> {
    if passphrase.expose_secret().trim().is_empty() {
        return Err(VaultError::EmptyPassphrase);
    }
    Ok(())
}

fn serialize_backup_json(
    info: &VaultInfo,
    items: &[(ItemMeta, ItemPayload)],
) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    let mut item_refs = Vec::with_capacity(items.len());
    for (meta, payload) in items {
        if meta.vault_id != info.id {
            return Err(VaultError::VaultIdMismatch);
        }
        if meta.deleted {
            return Err(VaultError::Tombstone);
        }
        if meta.kind != payload.kind() {
            return Err(VaultError::ItemKindMismatch);
        }
        item_refs.push(BackupItemRef { meta, payload });
    }

    let doc = BackupDocumentRef {
        format: BACKUP_FORMAT,
        version: BACKUP_VERSION,
        vault: info,
        items: item_refs,
    };

    let bytes = serde_json::to_vec(&doc).map_err(|e| {
        VaultError::BackupFormat(format!("serialization failed: {:?}", e.classify()))
    })?;
    Ok(Zeroizing::new(bytes))
}

fn parse_backup_json(
    bytes: &[u8],
) -> Result<(VaultInfo, Vec<(ItemMeta, ItemPayload)>), VaultError> {
    let doc: BackupDocumentDe<'_> = serde_json::from_slice(bytes).map_err(|e| {
        VaultError::BackupFormat(format!(
            "{:?} error at line {} column {}",
            e.classify(),
            e.line(),
            e.column()
        ))
    })?;

    if doc.format != BACKUP_FORMAT {
        return Err(VaultError::BackupFormat(
            "unexpected backup format identifier".into(),
        ));
    }
    if doc.version != BACKUP_VERSION {
        return Err(VaultError::BackupFormat(format!(
            "unsupported backup version: {}",
            doc.version
        )));
    }

    let mut out = Vec::with_capacity(doc.items.len());
    for item in doc.items {
        if item.meta.vault_id != doc.vault.id {
            return Err(VaultError::VaultIdMismatch);
        }
        if item.meta.deleted {
            return Err(VaultError::Tombstone);
        }
        let payload = ItemPayload::from_json(item.meta.kind, item.payload.get().as_bytes())?;
        out.push((item.meta, payload));
    }

    Ok((doc.vault, out))
}

/// Export a vault and its decrypted items as an `age`-encrypted (scrypt passphrase) backup.
///
/// The plaintext JSON buffer is zeroized before returning. Empty or whitespace-only passphrases
/// are refused with [`VaultError::EmptyPassphrase`] (never falls back to plaintext).
///
/// # Errors
/// - [`VaultError::EmptyPassphrase`] if `passphrase` is empty or whitespace-only
/// - [`VaultError::PassphraseTooShort`] if it has fewer than [`MIN_PASSWORD_CHARS`]
/// - [`VaultError::VaultIdMismatch`], [`VaultError::Tombstone`], or
///   [`VaultError::ItemKindMismatch`] if any item is inconsistent with `info`
/// - [`VaultError::BackupEncryptFailed`] on encryption failure
pub fn export_encrypted(
    info: &VaultInfo,
    items: &[(ItemMeta, ItemPayload)],
    passphrase: &SecretString,
) -> Result<Vec<u8>, VaultError> {
    check_passphrase(passphrase)?;
    if passphrase.expose_secret().chars().count() < MIN_PASSWORD_CHARS {
        return Err(VaultError::PassphraseTooShort {
            min: MIN_PASSWORD_CHARS,
        });
    }
    let plaintext = serialize_backup_json(info, items)?;

    let age_pass = age::secrecy::SecretString::from(passphrase.expose_secret().to_owned());
    let encryptor = age::Encryptor::with_user_passphrase(age_pass);

    let mut out = Vec::new();
    let mut writer = encryptor
        .wrap_output(&mut out)
        .map_err(|_| VaultError::BackupEncryptFailed)?;
    writer
        .write_all(&plaintext)
        .map_err(|_| VaultError::BackupEncryptFailed)?;
    writer
        .finish()
        .map_err(|_| VaultError::BackupEncryptFailed)?;

    Ok(out)
}

/// Decrypt and import an `age`-encrypted vault backup.
///
/// Rejects inputs or decrypted payloads larger than [`MAX_BACKUP_BYTES`] (64 MiB), refuses empty
/// or whitespace-only passphrases, and zeroizes the decrypted plaintext buffer before returning.
///
/// # Errors
/// - [`VaultError::EmptyPassphrase`] if `passphrase` is empty or whitespace-only
/// - [`VaultError::BackupTooLarge`] if input or decrypted plaintext exceeds 64 MiB
/// - [`VaultError::BackupDecryptFailed`] if the passphrase is wrong or the ciphertext is tampered
/// - [`VaultError::BackupFormat`] or [`VaultError::InvalidPayload`] if the inner JSON is invalid
pub fn import_encrypted(
    bytes: &[u8],
    passphrase: &SecretString,
) -> Result<(VaultInfo, Vec<(ItemMeta, ItemPayload)>), VaultError> {
    check_passphrase(passphrase)?;
    if bytes.len() > MAX_BACKUP_BYTES {
        return Err(VaultError::BackupTooLarge {
            max: MAX_BACKUP_BYTES,
        });
    }

    let decryptor =
        age::Decryptor::new_buffered(bytes).map_err(|_| VaultError::BackupDecryptFailed)?;
    let age_pass = age::secrecy::SecretString::from(passphrase.expose_secret().to_owned());
    let identity = age::scrypt::Identity::new(age_pass);

    let reader = decryptor
        .decrypt(std::iter::once(&identity as &dyn age::Identity))
        .map_err(|_| VaultError::BackupDecryptFailed)?;

    let mut plaintext = Zeroizing::new(Vec::new());
    let limit = (MAX_BACKUP_BYTES as u64).saturating_add(1);
    reader
        .take(limit)
        .read_to_end(&mut plaintext)
        .map_err(|_| VaultError::BackupDecryptFailed)?;

    if plaintext.len() > MAX_BACKUP_BYTES {
        return Err(VaultError::BackupTooLarge {
            max: MAX_BACKUP_BYTES,
        });
    }

    parse_backup_json(&plaintext)
}

/// Export a vault and its items as unencrypted JSON.
///
/// Requires [`PlaintextExportConfirmation::IUnderstandThisWritesSecretsInPlaintext`] to make
/// plaintext secret export explicit at the call site. Returned bytes are wrapped in [`Zeroizing`].
///
/// # Errors
/// - [`VaultError::VaultIdMismatch`], [`VaultError::Tombstone`], or
///   [`VaultError::ItemKindMismatch`] if any item is inconsistent with `info`
/// - [`VaultError::BackupFormat`] on JSON serialization failure
pub fn export_plaintext(
    info: &VaultInfo,
    items: &[(ItemMeta, ItemPayload)],
    confirm: PlaintextExportConfirmation,
) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    match confirm {
        PlaintextExportConfirmation::IUnderstandThisWritesSecretsInPlaintext => {
            serialize_backup_json(info, items)
        }
    }
}
