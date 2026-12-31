//! FFI-friendly facade for mobile (iOS SwiftUI / Android Jetpack Compose via UniFFI,
//! or Flutter via `flutter_rust_bridge`).
//!
//! All public types are plain, serializable value structs with explicit error enums and
//! zero secret leakage.

use std::path::Path;
use std::sync::Mutex;

use core_domain::{
    HealthReport, Host, Hostname, ItemId, ItemKind, ItemMeta, ItemPayload, Label, Port, Snippet,
    Timestamp, Username, VaultId, VaultInfo,
};
use core_store::{VaultIndex, VaultStore};
use core_sync::PairingSession;
use core_theme::{ContrastAudit, ThemePreset, audit_theme_contrast, builtin_presets};
use core_vault::{KdfParams, UnlockedVault, create_vault, unlock_with_password};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// FFI-safe error enum (no secrets ever appear in messages).
#[derive(Debug, Error)]
pub enum FfiError {
    #[error("vault is locked")]
    Locked,
    #[error("vault error: {0}")]
    Vault(String),
    #[error("store error: {0}")]
    Store(String),
    #[error("sync error: {0}")]
    Sync(String),
    #[error("validation error: {0}")]
    Validation(String),
}

/// Redacted host card summary safe for mobile UI lists.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileHostSummary {
    pub id: String,
    pub label: String,
    pub hostname: String,
    pub port: u16,
    pub username: Option<String>,
    pub environment: String,
    pub prefer_mosh: bool,
    pub tmux_auto_attach: Option<String>,
}

/// Redacted snippet summary for the mobile one-tap snippet sheet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileSnippetSummary {
    pub id: String,
    pub label: String,
    pub command: String,
    pub placeholders: Vec<String>,
    pub auto_execute: bool,
}

/// Mobile-ready vault handle wrapping SQLite storage, unlocked vault key, and in-memory index.
pub struct MobileVaultHandle {
    store: Mutex<VaultStore>,
    state: Mutex<Option<(VaultId, UnlockedVault, VaultIndex)>>,
}

impl MobileVaultHandle {
    /// Open or initialize the mobile SQLite vault database at `db_path`.
    ///
    /// # Errors
    /// Returns [`FfiError::Store`] on SQLite failure.
    pub fn open(db_path: &Path) -> Result<Self, FfiError> {
        let store = VaultStore::open(db_path).map_err(|e| FfiError::Store(e.to_string()))?;
        Ok(Self {
            store: Mutex::new(store),
            state: Mutex::new(None),
        })
    }

    /// Create a new local vault and return its recovery key (display once to user).
    ///
    /// # Errors
    /// Returns [`FfiError`] on validation, crypto, or storage failure.
    pub fn create_local_vault(
        &self,
        name: &str,
        master_password: &str,
    ) -> Result<(String, String), FfiError> {
        let vid = VaultId::new();
        let label = Label::new(name).map_err(|e| FfiError::Validation(e.to_string()))?;
        let params = KdfParams::default();
        let pw = SecretString::from(master_password.to_owned());
        let (header, unlocked, recovery) =
            create_vault(vid, &pw, params).map_err(|e| FfiError::Vault(e.to_string()))?;

        let info = VaultInfo {
            id: vid,
            name: label,
            created_at: Timestamp::now(),
        };
        self.store
            .lock()
            .map_err(|_| FfiError::Locked)?
            .create_vault(&info, &header)
            .map_err(|e| FfiError::Store(e.to_string()))?;

        if let Ok(mut st) = self.state.lock() {
            *st = Some((vid, unlocked, VaultIndex::default()));
        }
        Ok((
            vid.to_string(),
            recovery.to_crockford().expose_secret().to_owned(),
        ))
    }

    /// Unlock an existing vault by ID and master password.
    ///
    /// # Errors
    /// Returns [`FfiError`] if the password is wrong or vault is missing.
    pub fn unlock(&self, vault_id: &str, master_password: &str) -> Result<(), FfiError> {
        let vid: VaultId = vault_id
            .parse()
            .map_err(|e: core_domain::ValidationError| FfiError::Validation(e.to_string()))?;
        let store = self.store.lock().map_err(|_| FfiError::Locked)?;
        let (_, header) = store
            .get_vault(vid)
            .map_err(|e| FfiError::Store(e.to_string()))?;
        let pw = SecretString::from(master_password.to_owned());
        let unlocked =
            unlock_with_password(&header, &pw).map_err(|e| FfiError::Vault(e.to_string()))?;
        let items = store
            .list_items(&unlocked)
            .map_err(|e| FfiError::Store(e.to_string()))?;
        let index = VaultIndex::from_items(items);
        drop(store);

        if let Ok(mut st) = self.state.lock() {
            *st = Some((vid, unlocked, index));
        }
        Ok(())
    }

    /// Lock the vault immediately, dropping and zeroizing the vault key in memory.
    pub fn lock(&self) {
        if let Ok(mut st) = self.state.lock() {
            *st = None;
        }
    }

    /// Add a host to the currently unlocked vault.
    ///
    /// # Errors
    /// Returns [`FfiError`] if locked or fields are invalid.
    pub fn add_host(
        &self,
        label: &str,
        hostname: &str,
        port: u16,
        username: Option<&str>,
        prefer_mosh: bool,
    ) -> Result<String, FfiError> {
        let mut st = self.state.lock().map_err(|_| FfiError::Locked)?;
        let (vid, unlocked, index) = st.as_mut().ok_or(FfiError::Locked)?;

        let mut host = Host::new(
            Label::new(label).map_err(|e| FfiError::Validation(e.to_string()))?,
            Hostname::new(hostname).map_err(|e| FfiError::Validation(e.to_string()))?,
        );
        host.port = Port::new(port).map_err(|e| FfiError::Validation(e.to_string()))?;
        host.username = username
            .filter(|u| !u.trim().is_empty())
            .map(Username::new)
            .transpose()
            .map_err(|e| FfiError::Validation(e.to_string()))?;
        host.prefer_mosh = prefer_mosh;

        let meta = ItemMeta::new(*vid, ItemKind::Host);
        let payload = ItemPayload::Host(host);
        self.store
            .lock()
            .map_err(|_| FfiError::Locked)?
            .put_item(unlocked, &meta, &payload)
            .map_err(|e| FfiError::Store(e.to_string()))?;
        let id = meta.id.to_string();
        index.insert(meta, payload);
        Ok(id)
    }

    /// List host cards matching `query`.
    ///
    /// # Errors
    /// Returns [`FfiError::Locked`] if the vault is locked.
    pub fn search_hosts(&self, query: &str) -> Result<Vec<MobileHostSummary>, FfiError> {
        let st = self.state.lock().map_err(|_| FfiError::Locked)?;
        let (_, _, index) = st.as_ref().ok_or(FfiError::Locked)?;
        Ok(index
            .search_hosts(query)
            .into_iter()
            .map(|(m, h)| MobileHostSummary {
                id: m.id.to_string(),
                label: h.label.as_str().to_owned(),
                hostname: h.hostname.as_str().to_owned(),
                port: h.port.get(),
                username: h.username.as_ref().map(|u| u.as_str().to_owned()),
                environment: h.environment.name().unwrap_or("none").to_owned(),
                prefer_mosh: h.prefer_mosh,
                tmux_auto_attach: h.tmux_auto_attach.clone(),
            })
            .collect())
    }

    /// List snippets for the mobile snippet sheet.
    ///
    /// # Errors
    /// Returns [`FfiError::Locked`] if the vault is locked.
    pub fn list_snippets(&self) -> Result<Vec<MobileSnippetSummary>, FfiError> {
        let st = self.state.lock().map_err(|_| FfiError::Locked)?;
        let (_, _, index) = st.as_ref().ok_or(FfiError::Locked)?;
        Ok(index
            .snippets()
            .map(|(m, s): &(ItemMeta, Snippet)| MobileSnippetSummary {
                id: m.id.to_string(),
                label: s.label.as_str().to_owned(),
                command: s.command.clone(),
                placeholders: s.placeholders(),
                auto_execute: s.auto_execute,
            })
            .collect())
    }

    /// Run a Watchtower-style security health audit on the unlocked vault.
    ///
    /// # Errors
    /// Returns [`FfiError::Locked`] if the vault is locked.
    pub fn health_report(&self) -> Result<HealthReport, FfiError> {
        let st = self.state.lock().map_err(|_| FfiError::Locked)?;
        let (_, _, index) = st.as_ref().ok_or(FfiError::Locked)?;
        Ok(index.health_report())
    }

    /// Export all hosts as OpenSSH `ssh_config` text (secret-free).
    ///
    /// # Errors
    /// Returns [`FfiError::Locked`] if the vault is locked.
    pub fn export_ssh_config(&self) -> Result<String, FfiError> {
        let st = self.state.lock().map_err(|_| FfiError::Locked)?;
        let (_, _, index) = st.as_ref().ok_or(FfiError::Locked)?;
        let hosts: Vec<_> = index.hosts().cloned().collect();
        let tunnels: Vec<_> = index.tunnels().cloned().collect();
        Ok(core_sshconfig::export_ssh_config(&hosts, &tunnels))
    }

    /// Delete an item by ID (writes a tombstone).
    ///
    /// # Errors
    /// Returns [`FfiError`] if locked, invalid ID, or SQLite fails.
    pub fn delete_item(&self, item_id: &str) -> Result<(), FfiError> {
        let id: ItemId = item_id
            .parse()
            .map_err(|e: core_domain::ValidationError| FfiError::Validation(e.to_string()))?;
        let mut st = self.state.lock().map_err(|_| FfiError::Locked)?;
        let (vid, _, index) = st.as_mut().ok_or(FfiError::Locked)?;
        let meta = index
            .host(id)
            .map(|(m, _)| *m)
            .or_else(|| index.snippet(id).map(|(m, _)| *m))
            .or_else(|| index.tunnel(id).map(|(m, _)| *m))
            .ok_or_else(|| FfiError::Validation("item not found".into()))?;
        self.store
            .lock()
            .map_err(|_| FfiError::Locked)?
            .delete_item(*vid, &meta)
            .map_err(|e| FfiError::Store(e.to_string()))?;
        index.remove(id);
        Ok(())
    }
}

/// Return all built-in theme presets for mobile UIs.
#[must_use]
pub fn mobile_theme_presets() -> Vec<ThemePreset> {
    builtin_presets()
}

/// Audit a theme preset for WCAG 2.2 AA contrast.
#[must_use]
pub fn audit_preset(preset: &ThemePreset) -> ContrastAudit {
    audit_theme_contrast(&preset.terminal)
}

/// Generate a fresh LAN P2P pairing QR URI and 6-digit SAS code.
///
/// # Errors
/// Returns [`FfiError::Sync`] if the system has no random bytes to give.
pub fn generate_lan_pairing(listen_addr: &str) -> Result<(String, String), FfiError> {
    let session = PairingSession::generate().map_err(|e| FfiError::Sync(e.to_string()))?;
    Ok((
        session.to_qr_uri(listen_addr),
        session.sas_code().to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_facade_end_to_end_lifecycle() {
        let dir = std::env::temp_dir().join(format!("acorn-ffi-{}", uuid::Uuid::now_v7()));
        let db = dir.join("vault.db");
        let handle = MobileVaultHandle::open(&db).unwrap();
        let (vid, recovery) = handle
            .create_local_vault("Mobile", "correct-horse-battery")
            .unwrap();
        assert!(!recovery.is_empty());

        let host_id = handle
            .add_host("edge-mosh", "10.0.0.2", 22, Some("ops"), true)
            .unwrap();
        assert_eq!(handle.search_hosts("mosh").unwrap().len(), 1);
        assert_eq!(handle.health_report().unwrap().score, 100);
        assert!(
            handle
                .export_ssh_config()
                .unwrap()
                .contains("Host edge-mosh")
        );

        handle.lock();
        assert!(handle.search_hosts("").is_err());

        handle.unlock(&vid, "correct-horse-battery").unwrap();
        assert_eq!(handle.search_hosts("").unwrap().len(), 1);
        handle.delete_item(&host_id).unwrap();
        assert!(handle.search_hosts("").unwrap().is_empty());

        let _ = std::fs::remove_dir_all(dir);
    }
}
