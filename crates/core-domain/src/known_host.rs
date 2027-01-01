use serde::{Deserialize, Serialize};

use crate::{ItemId, Newer, Port, Timestamp, ValidationError};

/// What a known-host entry means, mirroring OpenSSH `known_hosts` markers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnownHostMarker {
    /// A trusted host key.
    #[default]
    Trusted,
    /// `@cert-authority`: the key signs host certificates for matching hosts.
    CertAuthority,
    /// `@revoked`: the key must never be accepted.
    Revoked,
}

/// A host-key trust decision, stored in the vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "KnownHostRaw")]
pub struct KnownHost {
    /// A hostname or an OpenSSH pattern (`*.example.com`). Matching lives in `core-ssh`.
    pub pattern: String,
    #[serde(default)]
    pub port: Port,
    /// Key algorithm name as in OpenSSH, e.g. `ssh-ed25519`.
    pub algorithm: String,
    /// Base64 key blob as in OpenSSH `known_hosts`.
    pub public_key: String,
    #[serde(default)]
    pub marker: KnownHostMarker,
    pub added_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// The saved host it was accepted for. Only then it counts at that host's other addresses:
    /// another network may have another machine at the same private address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<ItemId>,
    #[serde(flatten)]
    pub newer: Newer,
}

impl KnownHost {
    /// # Errors
    /// Empty, oversized, or malformed pattern, algorithm, or key.
    pub fn validate(&self) -> Result<(), ValidationError> {
        let p = &self.pattern;
        if p.is_empty() {
            return Err(ValidationError::Empty { field: "pattern" });
        }
        if p.len() > 1024 {
            return Err(ValidationError::TooLong {
                field: "pattern",
                max: 1024,
            });
        }
        if p.starts_with('-') {
            return Err(ValidationError::LeadingDash { field: "pattern" });
        }
        if p.chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == ',')
        {
            return Err(ValidationError::InvalidChar { field: "pattern" });
        }
        let a = &self.algorithm;
        if a.is_empty() {
            return Err(ValidationError::Empty { field: "algorithm" });
        }
        if a.len() > 64 || !a.chars().all(|c| c.is_ascii_graphic()) {
            return Err(ValidationError::InvalidChar { field: "algorithm" });
        }
        let k = &self.public_key;
        if k.is_empty() {
            return Err(ValidationError::Empty {
                field: "public_key",
            });
        }
        if k.len() > 16 * 1024 {
            return Err(ValidationError::TooLong {
                field: "public_key",
                max: 16 * 1024,
            });
        }
        if !k
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))
        {
            return Err(ValidationError::InvalidChar {
                field: "public_key",
            });
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct KnownHostRaw {
    pattern: String,
    #[serde(default)]
    port: Port,
    algorithm: String,
    public_key: String,
    #[serde(default)]
    marker: KnownHostMarker,
    added_at: Timestamp,
    #[serde(default)]
    comment: Option<String>,
    #[serde(default)]
    server: Option<ItemId>,
    #[serde(flatten)]
    newer: Newer,
}

impl TryFrom<KnownHostRaw> for KnownHost {
    type Error = ValidationError;
    fn try_from(r: KnownHostRaw) -> Result<Self, Self::Error> {
        let k = KnownHost {
            pattern: r.pattern,
            port: r.port,
            algorithm: r.algorithm,
            public_key: r.public_key,
            marker: r.marker,
            added_at: r.added_at,
            comment: r.comment,
            server: r.server,
            newer: r.newer,
        };
        k.validate()?;
        Ok(k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kh() -> KnownHost {
        KnownHost {
            pattern: "example.com".into(),
            port: Port::SSH,
            algorithm: "ssh-ed25519".into(),
            public_key: "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl"
                .into(),
            marker: KnownHostMarker::Trusted,
            added_at: Timestamp(1),
            comment: None,
            server: None,
            newer: crate::Newer::default(),
        }
    }

    #[test]
    fn valid_round_trip() {
        let k = kh();
        k.validate().unwrap();
        let json = serde_json::to_string(&k).unwrap();
        assert_eq!(serde_json::from_str::<KnownHost>(&json).unwrap(), k);
    }

    #[test]
    fn rejects_bad_fields() {
        let mut k = kh();
        k.public_key = "not base64!".into();
        assert!(k.validate().is_err());
        let mut k = kh();
        k.pattern = "a,b".into();
        assert!(k.validate().is_err());
        let mut k = kh();
        k.algorithm = String::new();
        assert!(k.validate().is_err());
        let mut k = kh();
        k.pattern = "*.example.com".into();
        k.marker = KnownHostMarker::CertAuthority;
        assert!(k.validate().is_ok());
    }
}
