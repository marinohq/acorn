//! End-to-end encrypted vault sync:
//! - Bring-your-own folder sync (Syncthing, Git, iCloud Drive) with authenticated files,
//!   rollback detection, a signed history per item and conflict copies.
//! - Zero-cloud Encrypted LAN P2P Pairing (QR code + 6-digit SAS + XChaCha20-Poly1305).

pub mod folder;
pub mod p2p;

use thiserror::Error;

pub use folder::{
    Accept, FolderContents, Outgoing, SyncComputer, SyncReport, join_contents, join_vault,
    merge_folder, read_folder, sync_vault, vaults_in_folder,
};
pub use p2p::{
    P2pSyncListener, PairingSession, p2p_exchange_with_qr, p2p_recv_frame, p2p_send_frame,
};

/// Errors returned by sync operations. Never contain secret material.
#[derive(Debug, Error)]
pub enum SyncError {
    #[error("sync io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("a file in the sync folder can't be read")]
    CorruptEnvelope,
    #[error("the sync folder holds far more than a vault")]
    TooBig,
    #[error("opening this vault would take far more memory or time than Acorn ever asks for")]
    TooMuchWork,
    #[error("the sync folder holds a different vault")]
    VaultMismatch,
    #[error("a file in the sync folder wasn't written by someone who can open this vault")]
    DeviceAuthFailed,
    #[error("an item in the sync folder wasn't written by someone who can open this vault")]
    ItemAuthFailed,
    #[error(
        "another version of Acorn wrote this sync folder (format {0}). Use the same version everywhere, with an empty folder"
    )]
    UnsupportedFormat(u16),
    #[error("the sync folder is older than last time (step {found}, expected {expected_min})")]
    RollbackDetected { expected_min: u64, found: u64 },
    #[error("this sync would delete {deleted} of the {of} items here")]
    ManyDeletions { deleted: usize, of: usize },
    #[error("vault error: {0}")]
    Vault(#[from] core_vault::VaultError),
    #[error("storage error: {0}")]
    Store(#[from] core_store::StoreError),
    #[error("invalid item: {0}")]
    Domain(#[from] core_domain::ValidationError),
    #[error("invalid LAN pairing QR URI")]
    InvalidPairingUri,
    #[error("LAN sync frame decryption failed")]
    Crypto,
}
