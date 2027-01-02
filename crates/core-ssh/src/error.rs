//! Error types for `core-ssh`.
//!
//! Every `Display` and `Debug` implementation in this module is guaranteed to be
//! free of secrets (passwords, passphrases, private key material).

use core_domain::{Hostname, ItemId, KnownHost, KnownHostMarker, Port, Timestamp, ValidationError};
use thiserror::Error;

use crate::hostkey::HostKeyDecision;

/// Details of a host-key verification failure, carried inside [`ConnectError::HostKeyRejected`].
///
/// Includes the presented key's algorithm and base64 blob so the UI can display the
/// fingerprint for user confirmation and construct a [`KnownHost`] to store in the vault
/// before retrying.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostKeyRejection {
    /// Target (or jump-hop) hostname that presented the key.
    pub host: Hostname,
    /// Target (or jump-hop) port.
    pub port: Port,
    /// Policy decision (`Unknown`, `Mismatch`, or `Revoked`; never `Trusted`).
    pub decision: HostKeyDecision,
    /// OpenSSH key algorithm name (e.g. `ssh-ed25519`).
    pub algorithm: String,
    /// OpenSSH base64-encoded public key blob.
    pub public_key: String,
    /// The saved host that this server is, if it is one.
    pub server: Option<ItemId>,
}

impl HostKeyRejection {
    /// Convert an [`HostKeyDecision::Unknown`] rejection into a [`KnownHost`] entry
    /// ready to store in the vault after explicit user confirmation.
    ///
    /// Returns `None` for [`HostKeyDecision::Mismatch`] or [`HostKeyDecision::Revoked`]
    /// to prevent accidental trust-on-mismatch.
    ///
    /// # Errors
    /// Returns [`ValidationError`] if the resulting `KnownHost` fails domain validation.
    pub fn into_trusted_known_host(
        &self,
        added_at: Timestamp,
    ) -> Result<Option<KnownHost>, ValidationError> {
        if !matches!(self.decision, HostKeyDecision::Unknown { .. }) {
            return Ok(None);
        }
        let kh = KnownHost {
            pattern: self.host.as_str().to_owned(),
            port: self.port,
            algorithm: self.algorithm.clone(),
            public_key: self.public_key.clone(),
            marker: KnownHostMarker::Trusted,
            added_at,
            comment: None,
            server: self.server,
            newer: core_domain::Newer::default(),
        };
        kh.validate()?;
        Ok(Some(kh))
    }
}

/// Errors returned while establishing an SSH session.
#[derive(Debug, Error)]
pub enum ConnectError {
    /// ProxyJump chain exceeded [`core_domain::MAX_JUMP_HOSTS`].
    #[error("proxy jump chain exceeds maximum of {max} hops")]
    TooManyJumpHops { max: usize },

    /// TCP connection or timeout failed.
    #[error("connection failed: {message}")]
    Transport { message: String },

    /// Connection timed out before completing handshake.
    #[error("connection timed out")]
    Timeout,

    /// The server proved who it is, and then left a question of the sign-in unanswered.
    #[error("the server stopped answering during the sign-in")]
    SignInTimeout,

    /// Host-key verification rejected the server (first-seen, mismatch, or revoked).
    #[error("host key rejected: {decision:?}", decision = .0.decision)]
    HostKeyRejected(Box<HostKeyRejection>),

    /// Private key or certificate could not be parsed (never contains key material).
    #[error("invalid key material: {reason}")]
    InvalidKey { reason: &'static str },

    /// All configured authentication methods failed.
    #[error("authentication failed (methods tried: {})", methods_tried.join(", "))]
    AuthFailed { methods_tried: Vec<&'static str> },

    /// The user dismissed an authentication prompt.
    #[error("sign-in cancelled")]
    AuthCancelled,

    /// The server hung up while SSH agent keys were being tried.
    #[error("the server closed the connection after {tried} SSH agent keys were tried")]
    AgentKeysExhausted { tried: usize },

    /// SSH protocol error during handshake or channel setup.
    #[error("ssh protocol error: {message}")]
    Protocol { message: String },
}

impl ConnectError {
    /// Whether this error is potentially transient and safe to retry with backoff.
    ///
    /// Host-key rejections, authentication failures, invalid keys, and configuration
    /// errors are never retryable.
    #[must_use]
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            Self::Transport { .. } | Self::Timeout | Self::SignInTimeout
        )
    }

    /// Whether trying again changes nothing until the user does something. Repeating a refused
    /// sign-in can also get this computer's address blocked.
    ///
    /// Not the opposite of [`ConnectError::is_retryable`]: a server that is just starting may
    /// break off in the middle of the handshake, and is worth another try.
    #[must_use]
    pub fn needs_user(&self) -> bool {
        !matches!(
            self,
            Self::Transport { .. } | Self::Timeout | Self::SignInTimeout | Self::Protocol { .. }
        )
    }
}

/// Errors returned by an established [`crate::Session`] or [`crate::Shell`].
#[derive(Debug, Error)]
pub enum SshError {
    /// Failed to open or operate on an SSH channel.
    #[error("ssh channel error: {message}")]
    Channel { message: String },

    /// The shell or session has already been closed.
    #[error("ssh channel closed")]
    Closed,

    /// Protocol-level error from the underlying transport.
    #[error("ssh protocol error: {message}")]
    Protocol { message: String },
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Ten refused sign-ins in a row can get the user's address blocked.
    #[test]
    fn a_refused_sign_in_waits_for_the_user_and_a_lost_line_does_not() {
        let refused = ConnectError::AuthFailed {
            methods_tried: vec!["password"],
        };
        assert!(refused.needs_user());
        assert!(ConnectError::AgentKeysExhausted { tried: 6 }.needs_user());
        assert!(!ConnectError::Timeout.needs_user());
        let message = String::new();
        assert!(!ConnectError::Protocol { message }.needs_user());
    }

    #[test]
    fn host_key_rejection_only_converts_unknown_to_known_host() {
        let host = Hostname::new("example.com").unwrap();
        let server = ItemId::new();
        let unknown = HostKeyRejection {
            host: host.clone(),
            port: Port::SSH,
            decision: HostKeyDecision::Unknown {
                fingerprint: "SHA256:abc".into(),
                algorithm: "ssh-ed25519".into(),
            },
            algorithm: "ssh-ed25519".into(),
            public_key: "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl"
                .into(),
            server: Some(server),
        };
        let kh = unknown
            .into_trusted_known_host(Timestamp(42))
            .unwrap()
            .expect("unknown converts to KnownHost");
        assert_eq!(kh.pattern, "example.com");
        assert_eq!(kh.port, Port::SSH);
        assert_eq!(kh.server, Some(server));
        assert_eq!(kh.marker, KnownHostMarker::Trusted);

        let mismatch = HostKeyRejection {
            host: host.clone(),
            port: Port::SSH,
            decision: HostKeyDecision::Mismatch {
                known_fingerprints: vec!["SHA256:old".into()],
                presented_fingerprint: "SHA256:new".into(),
                algorithm: "ssh-ed25519".into(),
            },
            algorithm: "ssh-ed25519".into(),
            public_key: unknown.public_key.clone(),
            server: None,
        };
        assert!(
            mismatch
                .into_trusted_known_host(Timestamp(42))
                .unwrap()
                .is_none()
        );

        let revoked = HostKeyRejection {
            host,
            port: Port::SSH,
            decision: HostKeyDecision::Revoked {
                fingerprint: "SHA256:rev".into(),
            },
            algorithm: "ssh-ed25519".into(),
            public_key: unknown.public_key,
            server: None,
        };
        assert!(
            revoked
                .into_trusted_known_host(Timestamp(42))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn retryable_classification() {
        assert!(
            ConnectError::Transport {
                message: "reset".into()
            }
            .is_retryable()
        );
        assert!(ConnectError::Timeout.is_retryable());
        assert!(
            !ConnectError::AuthFailed {
                methods_tried: vec!["password"]
            }
            .is_retryable()
        );
        assert!(!ConnectError::AuthCancelled.is_retryable());
        assert!(!ConnectError::AgentKeysExhausted { tried: 6 }.is_retryable());
        assert!(!ConnectError::InvalidKey { reason: "bad pem" }.is_retryable());
        assert!(!ConnectError::TooManyJumpHops { max: 8 }.is_retryable());
    }
}
