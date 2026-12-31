//! AES-128-OCB3 (RFC 7253) as Mosh uses it: a 96-bit nonce and a 128-bit tag.
//!
//! The work is done by the `ocb3` and `aes` crates from RustCrypto.

use aes::Aes128;
use ocb3::aead::{Aead, KeyInit, Payload};
use ocb3::{Nonce, Ocb3};

use crate::MoshError;

/// OCB3 tag length in bytes (128 bits, as used by Mosh).
pub const TAG_LEN: usize = 16;
/// OCB3 nonce length in bytes (96 bits, as used by Mosh).
pub const NONCE_LEN: usize = 12;

/// The cipher of one session.
pub struct Aes128Ocb3(Ocb3<Aes128>);

impl Aes128Ocb3 {
    /// Initialize AES-128-OCB3 from a 16-byte key.
    #[must_use]
    pub fn new(key: &[u8; 16]) -> Self {
        Self(Ocb3::new(key.into()))
    }

    /// Encrypt `plaintext` with associated data `aad` and 12-byte `nonce`.
    /// Returns `ciphertext || 16-byte tag`.
    ///
    /// # Errors
    /// [`MoshError::InvalidPacket`] if the input is longer than the cipher allows (1 GiB).
    pub fn encrypt(
        &self,
        nonce: &[u8; NONCE_LEN],
        aad: &[u8],
        plaintext: &[u8],
    ) -> Result<Vec<u8>, MoshError> {
        let msg = plaintext;
        self.0
            .encrypt(&Nonce::from(*nonce), Payload { msg, aad })
            .map_err(|_| MoshError::InvalidPacket)
    }

    /// Decrypt `ciphertext_and_tag` with associated data `aad` and 12-byte `nonce`.
    ///
    /// # Errors
    /// Returns [`MoshError::AuthFailed`] if the ciphertext is shorter than 16 bytes or
    /// the authentication tag does not match.
    pub fn decrypt(
        &self,
        nonce: &[u8; NONCE_LEN],
        aad: &[u8],
        ciphertext_and_tag: &[u8],
    ) -> Result<Vec<u8>, MoshError> {
        let msg = ciphertext_and_tag;
        self.0
            .decrypt(&Nonce::from(*nonce), Payload { msg, aad })
            .map_err(|_| MoshError::AuthFailed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex_to_bytes(s: &str) -> Vec<u8> {
        let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        (0..clean.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&clean[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn rfc_7253_appendix_a_vectors() {
        // RFC 7253 Appendix A, Key = 000102030405060708090A0B0C0D0E0F
        let key: [u8; 16] = hex_to_bytes("000102030405060708090A0B0C0D0E0F")
            .try_into()
            .unwrap();
        let ocb = Aes128Ocb3::new(&key);

        // Vector 1: N = BBAA99887766554433221100, A = "", P = ""
        let n1: [u8; 12] = hex_to_bytes("BBAA99887766554433221100").try_into().unwrap();
        let c1 = ocb.encrypt(&n1, b"", b"").unwrap();
        assert_eq!(c1, hex_to_bytes("785407BFFFC8AD9EDCC5520AC9111EE6"));
        assert_eq!(ocb.decrypt(&n1, b"", &c1).unwrap(), b"");

        // Vector 2: N = BBAA99887766554433221101, A = 00..07, P = 00..07
        let n2: [u8; 12] = hex_to_bytes("BBAA99887766554433221101").try_into().unwrap();
        let a2 = hex_to_bytes("0001020304050607");
        let p2 = hex_to_bytes("0001020304050607");
        let c2 = ocb.encrypt(&n2, &a2, &p2).unwrap();
        assert_eq!(
            c2,
            hex_to_bytes("6820B3657B6F615A5725BDA0D3B4EB3A257C9AF1F8F03009")
        );
        assert_eq!(ocb.decrypt(&n2, &a2, &c2).unwrap(), p2);

        // Vector 7: N = BBAA99887766554433221106, A = 00..17, P = 00..17 (24 bytes, full+partial)
        let n7: [u8; 12] = hex_to_bytes("BBAA99887766554433221106").try_into().unwrap();
        let a7 = hex_to_bytes("000102030405060708090A0B0C0D0E0F1011121314151617");
        let p7 = hex_to_bytes("000102030405060708090A0B0C0D0E0F1011121314151617");
        let c7 = ocb.encrypt(&n7, &a7, &p7).unwrap();
        assert_eq!(c7.len(), p7.len() + TAG_LEN);
        // Round-trip & tamper rejection
        assert_eq!(ocb.decrypt(&n7, &a7, &c7).unwrap(), p7);
        let mut tampered = c7.clone();
        tampered[0] ^= 0x01;
        assert!(ocb.decrypt(&n7, &a7, &tampered).is_err());
    }

    /// The RFC's own check over every length from 0 to 127 bytes, text and associated data.
    #[test]
    fn rfc_7253_every_length() {
        let mut key = [0; 16];
        key[15] = 128;
        let ocb = Aes128Ocb3::new(&key);
        let zeros = [0; 128];
        let mut all = Vec::new();
        let mut n: u16 = 0;
        let mut nonce = || {
            n += 1;
            let mut nonce = [0; NONCE_LEN];
            nonce[10..].copy_from_slice(&n.to_be_bytes());
            nonce
        };
        for len in 0..128 {
            let s = &zeros[..len];
            all.extend(ocb.encrypt(&nonce(), s, s).unwrap());
            all.extend(ocb.encrypt(&nonce(), b"", s).unwrap());
            all.extend(ocb.encrypt(&nonce(), s, b"").unwrap());
        }
        assert_eq!(
            ocb.encrypt(&nonce(), &all, b"").unwrap(),
            hex_to_bytes("67E944D23256C5E0B6C61FA22FDF1EA2")
        );
    }
}
