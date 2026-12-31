use std::fmt;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ValidationError;

macro_rules! uuid7_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "Uuid", into = "Uuid")]
        pub struct $name(Uuid);

        impl $name {
            /// A fresh, time-ordered UUIDv7.
            #[must_use]
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }

            /// The 16 raw bytes (used in AEAD associated data).
            #[must_use]
            pub fn as_bytes(&self) -> &[u8; 16] {
                self.0.as_bytes()
            }

            /// Rebuild from 16 raw bytes. Fails unless the bytes are a UUIDv7.
            ///
            /// # Errors
            /// Returns [`ValidationError::InvalidId`] for non-v7 UUIDs.
            pub fn from_bytes(bytes: [u8; 16]) -> Result<Self, ValidationError> {
                Self::try_from(Uuid::from_bytes(bytes))
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl TryFrom<Uuid> for $name {
            type Error = ValidationError;
            fn try_from(u: Uuid) -> Result<Self, Self::Error> {
                if u.get_version_num() == 7 {
                    Ok(Self(u))
                } else {
                    Err(ValidationError::InvalidId(format!("{u} is not a UUIDv7")))
                }
            }
        }

        impl From<$name> for Uuid {
            fn from(id: $name) -> Uuid {
                id.0
            }
        }

        impl FromStr for $name {
            type Err = ValidationError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                let u = Uuid::parse_str(s).map_err(|e| ValidationError::InvalidId(e.to_string()))?;
                Self::try_from(u)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }
    };
}

uuid7_id!(
    /// Identifies a vault. Every item carries the ID of the vault it belongs to.
    VaultId
);
uuid7_id!(
    /// Identifies an item (host, credential, group, known host) within a vault.
    ItemId
);

/// Milliseconds since the Unix epoch (UTC).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Timestamp(pub i64);

impl Timestamp {
    /// The current wall-clock time.
    #[must_use]
    pub fn now() -> Self {
        let ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        Self(ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_ids_are_v7_and_unique() {
        let a = ItemId::new();
        let b = ItemId::new();
        assert_ne!(a, b);
        assert_eq!(Uuid::from(a).get_version_num(), 7);
    }

    #[test]
    fn parses_spec_vector_id() {
        let id: VaultId = "01900000-0000-7000-8000-000000000001".parse().unwrap();
        assert_eq!(id.as_bytes()[0], 0x01);
        assert_eq!(id.to_string(), "01900000-0000-7000-8000-000000000001");
    }

    #[test]
    fn rejects_non_v7() {
        // v4 UUID
        let r: Result<ItemId, _> = "550e8400-e29b-41d4-a716-446655440000".parse();
        assert!(matches!(r, Err(ValidationError::InvalidId(_))));
        let r: Result<ItemId, _> = serde_json::from_str("\"550e8400-e29b-41d4-a716-446655440000\"");
        assert!(r.is_err());
    }

    #[test]
    fn bytes_round_trip() {
        let id = ItemId::new();
        assert_eq!(ItemId::from_bytes(*id.as_bytes()).unwrap(), id);
    }

    #[test]
    fn timestamp_now_is_after_2025() {
        assert!(Timestamp::now().0 > 1_735_689_600_000);
    }
}
