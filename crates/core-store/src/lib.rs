//! SQLite persistence for encrypted vault items and an in-memory search index.

mod error;
mod index;
mod inherit;
mod migrations;
mod repo;
mod restore;
mod sync;

pub use error::StoreError;
pub use index::VaultIndex;
pub use migrations::CURRENT_SCHEMA_VERSION;
pub use repo::{StoredItem, VaultStore};
pub use restore::{RestoreReport, relabelled, same_content};
pub use sync::{ItemVersion, SyncChanges, SyncSnapshot, Tag};
