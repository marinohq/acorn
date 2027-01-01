use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{ItemId, Label, Newer, Username};

/// Login material, stored as its own item so hosts can share it and rotation happens once.
///
/// `Debug` is safe: every secret is a [`SecretString`], which prints `[REDACTED]`.
/// There is deliberately no `PartialEq` (no accidental non-constant-time compares).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Credential {
    pub label: Label,
    /// Overrides the host's username when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<Username>,
    pub secret: CredentialSecret,
    /// The password that this key was made to replace. Acorn finds a key again by it that is on
    /// the server already but not in use yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<ItemId>,
    #[serde(flatten)]
    pub newer: Newer,
}

/// How to authenticate.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CredentialSecret {
    Password {
        #[serde(serialize_with = "ser_secret", deserialize_with = "de_secret")]
        password: SecretString,
    },
    /// An OpenSSH-format private key (PEM text), optionally passphrase-protected.
    PrivateKey {
        #[serde(serialize_with = "ser_secret", deserialize_with = "de_secret")]
        private_key: SecretString,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            serialize_with = "ser_opt_secret",
            deserialize_with = "de_opt_secret"
        )]
        passphrase: Option<SecretString>,
        /// OpenSSH user certificate for the key (the text of `*-cert.pub`). Not secret.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        certificate: Option<String>,
    },
    /// Use the system SSH agent (`SSH_AUTH_SOCK`).
    Agent,
}

impl CredentialSecret {
    /// A short, non-secret name for UIs and logs.
    #[must_use]
    pub fn method(&self) -> &'static str {
        match self {
            Self::Password { .. } => "password",
            Self::PrivateKey { .. } => "private_key",
            Self::Agent => "agent",
        }
    }
}

// Serialization exposes the secret on purpose: the only consumer is the vault, which
// encrypts the serialized bytes. Callers must never serialize credentials anywhere else.
fn ser_secret<S: Serializer>(s: &SecretString, ser: S) -> Result<S::Ok, S::Error> {
    ser.serialize_str(s.expose_secret())
}

fn de_secret<'de, D: Deserializer<'de>>(de: D) -> Result<SecretString, D::Error> {
    String::deserialize(de).map(SecretString::from)
}

#[allow(clippy::ref_option)] // serde's serialize_with passes &Option<T>
fn ser_opt_secret<S: Serializer>(s: &Option<SecretString>, ser: S) -> Result<S::Ok, S::Error> {
    match s {
        Some(v) => ser.serialize_some(v.expose_secret()),
        None => ser.serialize_none(),
    }
}

fn de_opt_secret<'de, D: Deserializer<'de>>(de: D) -> Result<Option<SecretString>, D::Error> {
    Option::<String>::deserialize(de).map(|o| o.map(SecretString::from))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pw() -> Credential {
        Credential {
            label: Label::new("prod pw").unwrap(),
            username: None,
            secret: CredentialSecret::Password {
                password: SecretString::from("hunter2-very-secret"),
            },
            replaces: None,
            newer: crate::Newer::default(),
        }
    }

    #[test]
    fn debug_is_redacted() {
        let c = pw();
        let dbg = format!("{c:?}");
        assert!(!dbg.contains("hunter2"), "{dbg}");
        assert!(dbg.contains("REDACTED"));

        let k = CredentialSecret::PrivateKey {
            private_key: SecretString::from("-----BEGIN OPENSSH PRIVATE KEY-----abc"),
            passphrase: Some(SecretString::from("pass-phrase-xyz")),
            certificate: None,
        };
        let dbg = format!("{k:?}");
        assert!(
            !dbg.contains("BEGIN OPENSSH") && !dbg.contains("pass-phrase-xyz"),
            "{dbg}"
        );
    }

    #[test]
    fn serde_round_trip() {
        let json = serde_json::to_string(&pw()).unwrap();
        let back: Credential = serde_json::from_str(&json).unwrap();
        match back.secret {
            CredentialSecret::Password { password } => {
                assert_eq!(password.expose_secret(), "hunter2-very-secret");
            }
            other => panic!("wrong variant {}", other.method()),
        }

        let k = Credential {
            label: Label::new("key").unwrap(),
            username: Some(Username::new("root").unwrap()),
            secret: CredentialSecret::PrivateKey {
                private_key: SecretString::from("PEM"),
                passphrase: None,
                certificate: None,
            },
            replaces: None,
            newer: crate::Newer::default(),
        };
        let json = serde_json::to_string(&k).unwrap();
        assert!(!json.contains("passphrase") && !json.contains("certificate"));
        let back: Credential = serde_json::from_str(&json).unwrap();
        assert_eq!(back.secret.method(), "private_key");

        let a: Credential =
            serde_json::from_str(r#"{"label":"a","secret":{"type":"agent"}}"#).unwrap();
        assert_eq!(a.secret.method(), "agent");
    }
}
