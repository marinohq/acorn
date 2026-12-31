use thiserror::Error;

/// A domain value failed validation. Messages never contain secret material.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ValidationError {
    #[error("{field} must not be empty")]
    Empty { field: &'static str },
    #[error("{field} is too long (max {max})")]
    TooLong { field: &'static str, max: usize },
    #[error("{field} contains an invalid character")]
    InvalidChar { field: &'static str },
    #[error("{field} must not start with '-'")]
    LeadingDash { field: &'static str },
    #[error("port must be between 1 and 65535")]
    InvalidPort,
    #[error("invalid id: {0}")]
    InvalidId(String),
    #[error("too many jump hosts (max {max})")]
    TooManyJumpHosts { max: usize },
    #[error("duplicate jump host")]
    DuplicateJumpHost,
    #[error("unknown item kind {0}")]
    UnknownKind(u16),
    #[error("payload kind does not match the item kind")]
    KindMismatch,
    #[error("invalid payload: {0}")]
    Payload(String),
    #[error("missing snippet template variable: {name}")]
    MissingTemplateVar { name: String },
}
