use core_domain::{ItemId, ValidationError, VaultId};
use core_vault::VaultError;
use thiserror::Error;

/// Persistence errors. Never include secret material.
#[derive(Debug, Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("vault crypto error: {0}")]
    Vault(#[from] VaultError),
    #[error("domain validation error: {0}")]
    Domain(#[from] ValidationError),
    #[error("vault not found: {0}")]
    VaultNotFound(VaultId),
    #[error("there is already a vault here")]
    AlreadyHasVault,
    #[error("item not found: {0}")]
    ItemNotFound(ItemId),
    #[error("this was changed by another program or a sync in the meantime; look at it again")]
    ItemChangedElsewhere(ItemId),
    #[error("the password or recovery key was changed in the meantime; try again")]
    HeaderChangedElsewhere,
    #[error("this vault was last used by a newer version of Acorn (database version {0})")]
    NewerDatabase(u32),
    #[error("item vault_id does not match unlocked vault")]
    VaultMismatch,
    #[error("corrupt database row: {0}")]
    CorruptRow(&'static str),
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),
}
