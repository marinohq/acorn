use serde::{Deserialize, Serialize};

use crate::{
    Credential, Group, Host, ItemId, KnownHost, Label, Snippet, Timestamp, Tunnel, ValidationError,
    VaultId,
};

/// Item type tag. The numeric value is part of the AEAD associated data, so it is stable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u16", into = "u16")]
#[repr(u16)]
pub enum ItemKind {
    Host = 1,
    Credential = 2,
    Group = 3,
    KnownHost = 4,
    Snippet = 5,
    Tunnel = 6,
}

impl ItemKind {
    #[must_use]
    pub fn as_u16(self) -> u16 {
        self as u16
    }

    /// Current payload schema version for this kind.
    #[must_use]
    pub fn schema_version(self) -> u16 {
        1
    }
}

impl TryFrom<u16> for ItemKind {
    type Error = ValidationError;
    fn try_from(v: u16) -> Result<Self, Self::Error> {
        Ok(match v {
            1 => Self::Host,
            2 => Self::Credential,
            3 => Self::Group,
            4 => Self::KnownHost,
            5 => Self::Snippet,
            6 => Self::Tunnel,
            n => return Err(ValidationError::UnknownKind(n)),
        })
    }
}

impl From<ItemKind> for u16 {
    fn from(k: ItemKind) -> u16 {
        k.as_u16()
    }
}

/// Plaintext metadata stored next to each encrypted payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemMeta {
    pub id: ItemId,
    pub vault_id: VaultId,
    pub kind: ItemKind,
    pub schema_version: u16,
    /// Incremented on every change. Bound into the AEAD associated data.
    pub revision: u64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    /// Tombstone: the item was deleted. The payload is empty.
    pub deleted: bool,
}

impl ItemMeta {
    /// Metadata for a brand-new item (revision 1).
    #[must_use]
    pub fn new(vault_id: VaultId, kind: ItemKind) -> Self {
        let now = Timestamp::now();
        Self {
            id: ItemId::new(),
            vault_id,
            kind,
            schema_version: kind.schema_version(),
            revision: 1,
            created_at: now,
            updated_at: now,
            deleted: false,
        }
    }

    /// The metadata after an update: next revision, fresh `updated_at`.
    #[must_use]
    pub fn bumped(&self) -> Self {
        Self {
            revision: self.revision.saturating_add(1),
            updated_at: Timestamp::now().max(self.updated_at),
            ..*self
        }
    }

    /// The metadata of a tombstone for this item.
    #[must_use]
    pub fn tombstone(&self) -> Self {
        Self {
            deleted: true,
            ..self.bumped()
        }
    }
}

/// The decrypted content of an item.
// A vault holds hundreds of these at most, so a box per host would only add noise.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub enum ItemPayload {
    Host(Host),
    Credential(Credential),
    Group(Group),
    KnownHost(KnownHost),
    Snippet(Snippet),
    Tunnel(Tunnel),
}

impl ItemPayload {
    #[must_use]
    pub fn kind(&self) -> ItemKind {
        match self {
            Self::Host(_) => ItemKind::Host,
            Self::Credential(_) => ItemKind::Credential,
            Self::Group(_) => ItemKind::Group,
            Self::KnownHost(_) => ItemKind::KnownHost,
            Self::Snippet(_) => ItemKind::Snippet,
            Self::Tunnel(_) => ItemKind::Tunnel,
        }
    }

    /// Serialize to JSON bytes for encryption. The caller owns zeroizing the buffer.
    ///
    /// # Errors
    /// Serialization failure (not expected for valid domain values).
    pub fn to_json(&self) -> Result<Vec<u8>, ValidationError> {
        let r = match self {
            Self::Host(v) => serde_json::to_vec(v),
            Self::Credential(v) => serde_json::to_vec(v),
            Self::Group(v) => serde_json::to_vec(v),
            Self::KnownHost(v) => serde_json::to_vec(v),
            Self::Snippet(v) => serde_json::to_vec(v),
            Self::Tunnel(v) => serde_json::to_vec(v),
        };
        r.map_err(|e| ValidationError::Payload(e.to_string()))
    }

    /// Parse decrypted JSON bytes of a known kind. Validation runs during parsing.
    ///
    /// # Errors
    /// Malformed JSON or a value that fails validation. The error never echoes input.
    pub fn from_json(kind: ItemKind, bytes: &[u8]) -> Result<Self, ValidationError> {
        // serde_json errors can quote input; report only the position and category.
        let map = |e: serde_json::Error| {
            ValidationError::Payload(format!(
                "{:?} error at line {} column {}",
                e.classify(),
                e.line(),
                e.column()
            ))
        };
        Ok(match kind {
            ItemKind::Host => Self::Host(serde_json::from_slice(bytes).map_err(map)?),
            ItemKind::Credential => Self::Credential(serde_json::from_slice(bytes).map_err(map)?),
            ItemKind::Group => Self::Group(serde_json::from_slice(bytes).map_err(map)?),
            ItemKind::KnownHost => Self::KnownHost(serde_json::from_slice(bytes).map_err(map)?),
            ItemKind::Snippet => Self::Snippet(serde_json::from_slice(bytes).map_err(map)?),
            ItemKind::Tunnel => Self::Tunnel(serde_json::from_slice(bytes).map_err(map)?),
        })
    }
}

/// Non-secret vault descriptor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultInfo {
    pub id: VaultId,
    pub name: Label,
    pub created_at: Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CredentialSecret, Hostname};
    use secrecy::SecretString;

    #[test]
    fn kind_values_are_stable() {
        assert_eq!(ItemKind::Host.as_u16(), 1);
        assert_eq!(ItemKind::Credential.as_u16(), 2);
        assert_eq!(ItemKind::Group.as_u16(), 3);
        assert_eq!(ItemKind::KnownHost.as_u16(), 4);
        assert_eq!(ItemKind::try_from(9), Err(ValidationError::UnknownKind(9)));
    }

    #[test]
    fn meta_bump_and_tombstone() {
        let m = ItemMeta::new(VaultId::new(), ItemKind::Host);
        assert_eq!(m.revision, 1);
        let b = m.bumped();
        assert_eq!(b.revision, 2);
        assert_eq!(b.id, m.id);
        assert!(b.updated_at >= m.updated_at);
        let t = b.tombstone();
        assert!(t.deleted);
        assert_eq!(t.revision, 3);
    }

    #[test]
    fn payload_json_round_trip() {
        let h = Host::new(
            Label::new("a").unwrap(),
            Hostname::new("a.example").unwrap(),
        );
        let p = ItemPayload::Host(h.clone());
        let bytes = p.to_json().unwrap();
        match ItemPayload::from_json(ItemKind::Host, &bytes).unwrap() {
            ItemPayload::Host(back) => assert_eq!(back, h),
            other => panic!("wrong kind {:?}", other.kind()),
        }
    }

    #[test]
    fn payload_errors_do_not_echo_secrets() {
        // A credential missing its label: the error must not quote the password.
        let bad = br#"{"secret":{"type":"password","password":"topsecret-123"}}"#;
        let err = ItemPayload::from_json(ItemKind::Credential, bad)
            .unwrap_err()
            .to_string();
        assert!(!err.contains("topsecret"), "{err}");
        // A wrong-type field.
        let bad = br#"{"label":"x","secret":{"type":"password","password":12345678}}"#;
        let err = ItemPayload::from_json(ItemKind::Credential, bad)
            .unwrap_err()
            .to_string();
        assert!(!err.contains("12345678"), "{err}");
    }

    #[test]
    fn credential_payload_kind() {
        let c = Credential {
            label: Label::new("c").unwrap(),
            username: None,
            secret: CredentialSecret::Password {
                password: SecretString::from("x"),
            },
            replaces: None,
            newer: crate::Newer::default(),
        };
        assert_eq!(ItemPayload::Credential(c).kind(), ItemKind::Credential);
    }

    /// An older Acorn that saved a host lost what a newer one had put there.
    #[test]
    fn what_a_newer_version_saved_is_kept() {
        let id = ItemId::new();
        let items = [
            (
                ItemKind::Host,
                r#""label":"a","hostname":"b.example""#.to_owned(),
            ),
            (
                ItemKind::Credential,
                r#""label":"a","secret":{"type":"password","password":"pw"}"#.to_owned(),
            ),
            (ItemKind::Group, r#""label":"a""#.to_owned()),
            (
                ItemKind::KnownHost,
                r#""pattern":"a","algorithm":"ssh-ed25519","public_key":"AAAA","added_at":1"#
                    .to_owned(),
            ),
            (
                ItemKind::Snippet,
                r#""label":"a","command":"ls""#.to_owned(),
            ),
            (
                ItemKind::Tunnel,
                format!(
                    r#""label":"a","host_id":"{id}","kind":{{"type":"dynamic","bind_host":"localhost","bind_port":1080}}"#
                ),
            ),
        ];
        for (kind, known) in items {
            let json = format!(r#"{{{known},"from_2030":{{"deep":["s3cret",1]}}}}"#);
            let item = ItemPayload::from_json(kind, json.as_bytes()).unwrap();
            assert!(!format!("{item:?}").contains("s3cret"), "{kind:?}");
            let saved: serde_json::Value =
                serde_json::from_slice(&item.to_json().unwrap()).unwrap();
            assert_eq!(saved["from_2030"]["deep"][0], "s3cret", "{kind:?}");
            // Nothing is added to an item that has nothing unknown.
            assert!(saved.get("newer").is_none(), "{kind:?}");
        }
    }
}
