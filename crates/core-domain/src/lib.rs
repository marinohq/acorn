//! Domain types: vaults, hosts, groups, tags, credentials, known hosts.
//!
//! Pure types with validation and serde. No I/O and no crypto. Field newtypes
//! ([`Label`], [`Hostname`], [`Username`], [`Port`], [`Tag`]) validate on construction
//! and on deserialization, so a value of a domain type is always valid.
//!
//! Persistence model: every item has plaintext [`ItemMeta`] (IDs, kind, revision,
//! timestamps, tombstone) and an [`ItemPayload`] that is AEAD-encrypted by `core-vault`
//! before it reaches storage. Hostnames and usernames live in the payload, never the meta.

mod credential;
mod error;
mod extension;
mod fields;
mod health;
mod host;
mod ids;
mod item;
mod known_host;
mod lldp;
mod message;
mod newer;
mod proxy;
mod quick;
mod snippet;
mod tunnel;

pub use credential::{Credential, CredentialSecret};
pub use error::ValidationError;
pub use extension::{
    EXTENSION_FORMAT, Extension, ExtensionAction, ExtensionError, ExtensionInput, ExtensionStatus,
    ExtensionView, MAX_COLUMNS, MAX_EXTENSION_BYTES, RunIn, parse_json_rows, parse_rows,
    render_command,
};
pub use fields::{CustomEnvironment, Environment, Hostname, Label, Port, Tag, Username};
pub use health::{
    HealthFinding, HealthFindingKind, HealthReport, HealthSeverity, audit_vault_health,
};
pub use host::{Group, Host, MAX_JUMP_HOSTS, MAX_PORT_NAME, first_proxy};
pub use ids::{ItemId, Timestamp, VaultId};
pub use item::{ItemKind, ItemMeta, ItemPayload, VaultInfo};
pub use known_host::{KnownHost, KnownHostMarker};
pub use lldp::{LLDP_COMMAND, Neighbour, parse_lldp};
pub use message::{FoundServer, read_message};
pub use newer::Newer;
pub use proxy::{Proxy, ProxyKind};
pub use quick::QuickConnect;
pub use snippet::{MAX_SNIPPET_COMMAND_LEN, MAX_SNIPPET_DESC_LEN, Snippet};
pub use tunnel::{Tunnel, TunnelKind};
