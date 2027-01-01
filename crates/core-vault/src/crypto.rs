//! Internal cryptographic primitives for Vault Format v1.
//!
//! Construction (see `0003-vault-crypto.md`):
//! - KDF: Argon2id v0x13 (`m_kib`, `t_cost`, `p_cost`, out = 32B)
//! - Key separation: HKDF-SHA256 (`salt = None`, domain-separated `info`)
//! - AEAD: XChaCha20-Poly1305 (24-byte random nonces)

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use core_domain::{ItemMeta, VaultId};
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::{KdfParams, VaultError};

pub(crate) const INFO_KEK: &[u8] = b"vault/kek/v1";
pub(crate) const INFO_RECOVERY_KEK: &[u8] = b"vault/recovery-kek/v1";
pub(crate) const INFO_KEYCHAIN_KEK: &[u8] = b"vault/keychain-kek/v1";
pub(crate) const INFO_SYNC_MAC: &[u8] = b"vault/sync-mac/v1";
/// Key for what a computer says about itself in a sync folder.
pub(crate) const INFO_SYNC_DEVICE: &[u8] = b"vault/sync-device/v1";

pub(crate) const WRAP_AAD_PREFIX: &[u8] = b"vault/wrap/v1";
pub(crate) const ITEM_AAD_PREFIX: &[u8] = b"vault/item/v1";

pub(crate) const SLOT_PASSWORD: u8 = 1;
pub(crate) const SLOT_RECOVERY: u8 = 2;
pub(crate) const SLOT_KEYCHAIN: u8 = 3;

/// Expected ciphertext length of a wrapped 32-byte VK (32B plaintext + 16B Poly1305 tag).
pub(crate) const WRAPPED_VK_LEN: usize = 48;

pub(crate) fn random_bytes<const N: usize>() -> Result<[u8; N], VaultError> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).map_err(|_| VaultError::RandomnessFailed)?;
    Ok(buf)
}

pub(crate) fn derive_pk(
    password: &[u8],
    salt: &[u8; 16],
    kdf: KdfParams,
) -> Result<Zeroizing<[u8; 32]>, VaultError> {
    kdf.validate()?;
    let params = Params::new(kdf.m_kib, kdf.t_cost, kdf.p_cost, Some(32))
        .map_err(|_| VaultError::InvalidKdfParams("rejected by Argon2 parameter rules"))?;
    let a2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    a2.hash_password_into(password, salt, out.as_mut())
        .map_err(|_| VaultError::KdfFailed)?;
    Ok(out)
}

pub(crate) fn hkdf_expand_32(ikm: &[u8], info: &[u8]) -> Result<Zeroizing<[u8; 32]>, VaultError> {
    let hk = Hkdf::<Sha256>::new(None, ikm);
    let mut out = Zeroizing::new([0u8; 32]);
    hk.expand(info, out.as_mut())
        .map_err(|_| VaultError::KdfFailed)?;
    Ok(out)
}

pub(crate) fn wrap_aad(vault_id: VaultId, slot_kind: u8) -> [u8; 30] {
    let mut aad = [0u8; 30];
    aad[..13].copy_from_slice(WRAP_AAD_PREFIX);
    aad[13..29].copy_from_slice(vault_id.as_bytes());
    aad[29] = slot_kind;
    aad
}

pub(crate) fn item_aad(meta: &ItemMeta) -> [u8; 57] {
    let mut aad = [0u8; 57];
    aad[..13].copy_from_slice(ITEM_AAD_PREFIX);
    aad[13..29].copy_from_slice(meta.vault_id.as_bytes());
    aad[29..45].copy_from_slice(meta.id.as_bytes());
    aad[45..47].copy_from_slice(&meta.kind.as_u16().to_be_bytes());
    aad[47..49].copy_from_slice(&meta.schema_version.to_be_bytes());
    aad[49..57].copy_from_slice(&meta.revision.to_be_bytes());
    aad
}

/// Binds what a computer says about itself to the vault, the computer and its number, so that an
/// older or another computer's can't be put in its place.
pub(crate) fn device_aad(vault_id: VaultId, device: &[u8; 16], sequence: u64) -> [u8; 60] {
    let mut aad = [0u8; 60];
    aad[..20].copy_from_slice(INFO_SYNC_DEVICE);
    aad[20..36].copy_from_slice(vault_id.as_bytes());
    aad[36..52].copy_from_slice(device);
    aad[52..60].copy_from_slice(&sequence.to_be_bytes());
    aad
}

pub(crate) fn aead_encrypt(
    key: &[u8; 32],
    nonce: &[u8; 24],
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, VaultError> {
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher
        .encrypt(
            &XNonce::from(*nonce),
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| VaultError::EncryptionFailed)
}

pub(crate) fn aead_decrypt(
    key: &[u8; 32],
    nonce: &[u8; 24],
    aad: &[u8],
    ciphertext: &[u8],
) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let pt = cipher
        .decrypt(
            &XNonce::from(*nonce),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| VaultError::DecryptionFailed)?;
    Ok(Zeroizing::new(pt))
}

/// Serde helper for `[u8; 16]` encoded as lowercase hex.
pub(crate) mod hex_16 {
    use serde::{Deserialize, Deserializer, Serializer, de};

    pub(crate) fn serialize<S: Serializer>(bytes: &[u8; 16], ser: S) -> Result<S::Ok, S::Error> {
        ser.serialize_str(&hex::encode(bytes))
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<[u8; 16], D::Error> {
        let s = String::deserialize(de)?;
        let raw = hex::decode(&s).map_err(|_| de::Error::custom("invalid hex string"))?;
        raw.try_into()
            .map_err(|_| de::Error::custom("expected 16 bytes (32 hex chars)"))
    }
}

/// Serde helper for `[u8; 24]` encoded as lowercase hex.
pub(crate) mod hex_24 {
    use serde::{Deserialize, Deserializer, Serializer, de};

    pub(crate) fn serialize<S: Serializer>(bytes: &[u8; 24], ser: S) -> Result<S::Ok, S::Error> {
        ser.serialize_str(&hex::encode(bytes))
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<[u8; 24], D::Error> {
        let s = String::deserialize(de)?;
        let raw = hex::decode(&s).map_err(|_| de::Error::custom("invalid hex string"))?;
        raw.try_into()
            .map_err(|_| de::Error::custom("expected 24 bytes (48 hex chars)"))
    }
}

/// Serde helper for `Vec<u8>` encoded as lowercase hex.
pub(crate) mod hex_vec {
    use serde::{Deserialize, Deserializer, Serializer, de};

    pub(crate) fn serialize<S: Serializer>(bytes: &[u8], ser: S) -> Result<S::Ok, S::Error> {
        ser.serialize_str(&hex::encode(bytes))
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<u8>, D::Error> {
        let s = String::deserialize(de)?;
        hex::decode(&s).map_err(|_| de::Error::custom("invalid hex string"))
    }
}

#[cfg(test)]
mod tests {
    use core_domain::{ItemId, ItemKind, Timestamp};

    use super::*;

    /// Reproduces every deterministic test vector in `0003-vault-crypto.md` byte-for-byte.
    #[test]
    fn spec_vectors_byte_exact() -> Result<(), Box<dyn std::error::Error>> {
        let password = b"test-master-password-v1";
        let salt: [u8; 16] = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d,
            0x0e, 0x0f,
        ];
        let vault_id: VaultId = "01900000-0000-7000-8000-000000000001".parse()?;
        let item_id: ItemId = "01900000-0000-7000-8000-000000000002".parse()?;
        let vk = [0x42u8; 32];
        let recovery_key = [0x99u8; 32];
        let wrap_nonce = [0x24u8; 24];
        let rec_nonce = [0x25u8; 24];
        let item_nonce = [0x36u8; 24];
        let plaintext = br#"{"name":"prod-web-1","hostname":"10.0.1.5","port":22,"user":"deploy"}"#;

        let pk = derive_pk(password, &salt, KdfParams::owasp_floor())?;
        assert_eq!(
            hex::encode(pk.as_ref()),
            "caab5bc5c5058a06168c48b55684fe97db47b70d06055be6703cd085f4773678"
        );

        let kek = hkdf_expand_32(pk.as_ref(), INFO_KEK)?;
        assert_eq!(
            hex::encode(kek.as_ref()),
            "1e522a197b12728e8db912452f1306dfc6e3c52b7a0f5c7604f71104b477362d"
        );

        let rk_kek = hkdf_expand_32(&recovery_key, INFO_RECOVERY_KEK)?;
        assert_eq!(
            hex::encode(rk_kek.as_ref()),
            "352bb8ed966a70e5fbf94719040eff814a238a2e75a234d997f434dfb105fcfe"
        );

        let w_aad_pw = wrap_aad(vault_id, SLOT_PASSWORD);
        let wrapped_vk = aead_encrypt(&kek, &wrap_nonce, &w_aad_pw, &vk)?;
        assert_eq!(
            hex::encode(&wrapped_vk),
            "5fb57b2c929591fd5bfbc8dd94de5c3dea2cbdb34e97b3563d3c7f904eb5430bc5a8764d765e985243136174f1f72b9b"
        );

        let w_aad_rec = wrap_aad(vault_id, SLOT_RECOVERY);
        let wrapped_rk = aead_encrypt(&rk_kek, &rec_nonce, &w_aad_rec, &vk)?;
        assert_eq!(
            hex::encode(&wrapped_rk),
            "c60e6dfd9042d028540cdf29d4375cac3433bdb2af0ee983ab8a2eba3cad25f532e8a53db0ddec82a5580cd65f793b9d"
        );

        let meta = ItemMeta {
            id: item_id,
            vault_id,
            kind: ItemKind::Host,
            schema_version: 1,
            revision: 1,
            created_at: Timestamp(0),
            updated_at: Timestamp(0),
            deleted: false,
        };
        let i_aad = item_aad(&meta);
        let item_ct = aead_encrypt(&vk, &item_nonce, &i_aad, plaintext)?;
        assert_eq!(
            hex::encode(&item_ct),
            "dd853136aae023821a90f77d530fc3a5df262d65f64799cee85c5ab6ba1afbf23479fe21512fc5dcc540e521a87a92eace98f2d1af5f39f572650380ca12c1f9e52a4833114351afbfc1521fe754ff4fa3f99198bf"
        );

        Ok(())
    }
}
