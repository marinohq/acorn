//! 256-bit recovery key with Crockford Base32 encoding and tolerant parsing.

use std::fmt;
use std::str::FromStr;

use secrecy::{ExposeSecret, SecretBox, SecretString};
use zeroize::{Zeroize, Zeroizing};

use crate::VaultError;
use crate::crypto::random_bytes;

const CROCKFORD_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// 256 bits / 5 bits per symbol = 51.2 -> 52 Crockford Base32 symbols (4 trailing zero bits).
const CROCKFORD_LEN: usize = 52;
const GROUP_SIZE: usize = 4;

/// A random 256-bit recovery key that can unwrap a vault's key if the master password is lost.
///
/// Key bytes are held in a [`SecretBox`], zeroized on drop, never cloned, and redacted in `Debug`.
pub struct RecoveryKey(SecretBox<[u8; 32]>);

impl RecoveryKey {
    /// Generate a fresh random 256-bit recovery key from the OS CSPRNG.
    ///
    /// # Errors
    /// Returns [`VaultError::RandomnessFailed`] if the OS RNG fails.
    pub fn generate() -> Result<Self, VaultError> {
        let bytes = random_bytes::<32>()?;
        Ok(Self::from_bytes(bytes))
    }

    /// Construct a recovery key from 32 raw bytes (e.g. for deterministic test vectors).
    #[must_use]
    pub fn from_bytes(mut bytes: [u8; 32]) -> Self {
        let boxed = SecretBox::new(Box::new(bytes));
        bytes.zeroize();
        Self(boxed)
    }

    /// Format as Crockford Base32 grouped in 4-character blocks separated by `-` (52 symbols,
    /// 13 groups). Returned as a [`SecretString`] so the displayed text is zeroized on drop.
    #[must_use]
    pub fn to_crockford(&self) -> SecretString {
        let bytes = self.0.expose_secret();
        // 52 chars + 12 dashes = 64 bytes.
        let mut out = Zeroizing::new(String::with_capacity(CROCKFORD_LEN + 12));
        let mut bit_buf: u16 = 0;
        let mut bits_in_buf: u8 = 0;
        let mut emitted: usize = 0;

        for &b in bytes {
            bit_buf = (bit_buf << 8) | u16::from(b);
            bits_in_buf += 8;
            while bits_in_buf >= 5 {
                bits_in_buf -= 5;
                let idx = ((bit_buf >> bits_in_buf) & 0x1f) as usize;
                push_grouped(&mut out, CROCKFORD_ALPHABET[idx] as char, emitted);
                emitted += 1;
            }
        }
        if bits_in_buf > 0 {
            let idx = ((bit_buf << (5 - bits_in_buf)) & 0x1f) as usize;
            push_grouped(&mut out, CROCKFORD_ALPHABET[idx] as char, emitted);
        }

        SecretString::from(out.as_str())
    }

    /// Parse a Crockford Base32 recovery key.
    ///
    /// Tolerates dashes, ASCII whitespace, lowercase letters, and Crockford visual confusions
    /// (`I`/`i`/`L`/`l` -> `1`, `O`/`o` -> `0`). Rejects `U`/`u`, invalid characters, wrong
    /// lengths, and non-zero trailing padding bits.
    ///
    /// # Errors
    /// Returns [`VaultError::InvalidRecoveryKey`] on any malformed input.
    pub fn from_crockford(input: &str) -> Result<Self, VaultError> {
        let mut vals = Zeroizing::new([0u8; CROCKFORD_LEN]);
        let mut count = 0usize;

        for ch in input.chars() {
            if ch == '-' || ch.is_ascii_whitespace() {
                continue;
            }
            if count >= CROCKFORD_LEN {
                return Err(VaultError::InvalidRecoveryKey);
            }
            let v = decode_crockford_char(ch).ok_or(VaultError::InvalidRecoveryKey)?;
            vals[count] = v;
            count += 1;
        }

        if count != CROCKFORD_LEN {
            return Err(VaultError::InvalidRecoveryKey);
        }

        // 52 * 5 = 260 bits: 256 payload bits + 4 trailing zero padding bits.
        if (vals[CROCKFORD_LEN - 1] & 0x0f) != 0 {
            return Err(VaultError::InvalidRecoveryKey);
        }

        let mut out = Zeroizing::new([0u8; 32]);
        let mut bit_buf: u16 = 0;
        let mut bits_in_buf: u8 = 0;
        let mut out_idx = 0usize;

        for &v in vals.iter() {
            bit_buf = (bit_buf << 5) | u16::from(v);
            bits_in_buf += 5;
            if bits_in_buf >= 8 {
                bits_in_buf -= 8;
                if out_idx < 32 {
                    out[out_idx] = (bit_buf >> bits_in_buf) as u8;
                    out_idx += 1;
                }
            }
        }

        Ok(Self::from_bytes(*out))
    }

    pub(crate) fn expose_bytes(&self) -> &[u8; 32] {
        self.0.expose_secret()
    }
}

impl FromStr for RecoveryKey {
    type Err = VaultError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_crockford(s)
    }
}

impl fmt::Debug for RecoveryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryKey([REDACTED])")
    }
}

fn push_grouped(out: &mut String, ch: char, emitted: usize) {
    if emitted > 0 && emitted.is_multiple_of(GROUP_SIZE) {
        out.push('-');
    }
    out.push(ch);
}

fn decode_crockford_char(ch: char) -> Option<u8> {
    match ch.to_ascii_uppercase() {
        '0' | 'O' => Some(0),
        '1' | 'I' | 'L' => Some(1),
        '2' => Some(2),
        '3' => Some(3),
        '4' => Some(4),
        '5' => Some(5),
        '6' => Some(6),
        '7' => Some(7),
        '8' => Some(8),
        '9' => Some(9),
        'A' => Some(10),
        'B' => Some(11),
        'C' => Some(12),
        'D' => Some(13),
        'E' => Some(14),
        'F' => Some(15),
        'G' => Some(16),
        'H' => Some(17),
        'J' => Some(18),
        'K' => Some(19),
        'M' => Some(20),
        'N' => Some(21),
        'P' => Some(22),
        'Q' => Some(23),
        'R' => Some(24),
        'S' => Some(25),
        'T' => Some(26),
        'V' => Some(27),
        'W' => Some(28),
        'X' => Some(29),
        'Y' => Some(30),
        'Z' => Some(31),
        _ => None,
    }
}
