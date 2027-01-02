//! Tauri 2 desktop backend.
//!
//! Security boundary: secrets live only inside [`AppState`] (Rust core) and are
//! never serialized to the webview. Terminal bytes stream over `tauri::ipc::Channel`.

mod addresses;
mod agent_choice;
mod announced;
mod auth_prompt;
mod extensions;
mod file_window;
mod files;
mod fonts;
mod graphics;
mod groups;
mod guard;
mod import;
mod keys;
mod looks;
mod m2_m5;
mod message;
mod mosh;
mod network;
mod place;
mod recording;
mod remote;
mod runtime;
#[cfg(target_os = "linux")]
mod screen_lock;
mod stream;
mod sync;
mod sync_server;
mod to_key;
mod update;
mod vaults;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use core_domain::{
    Credential, CredentialSecret, Environment, Host, Hostname, ItemId, ItemKind, ItemMeta,
    ItemPayload, KnownHost, KnownHostMarker, Label, Port, QuickConnect, Tag, Timestamp, Username,
    VaultId, VaultInfo, first_proxy,
};
use core_sftp::TransferQueue;
use core_ssh::{
    ActiveTunnel, AuthMethod, ConnectError, ConnectTarget, HostKeyDecision, JumpHop, KeyProblem,
    KnownHostsFile, PtyRequest, Session, SshConfig, TrustSnapshot, connect_interactive_at,
    fingerprint_sha256_base64,
};
// The local agent is a Unix socket; core-ssh only exports the server on unix.
#[cfg(unix)]
use core_ssh::{AgentKeyRing, SshAgentServer};
use core_store::{VaultIndex, VaultStore};
use core_vault::{
    AutoLock, KdfParams, RecoveryKey, UnlockedVault, VaultError, VaultHeader, check_new_password,
    create_vault, renew_recovery_key, replace_password, unlock_with_password, unlock_with_recovery,
};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeBody, InvokeResponseBody, Request};
use tauri::{Manager as _, State};
use tokio::sync::{Mutex as AsyncMutex, watch};
use uuid::Uuid;

use crate::mosh::ShellInput;
use crate::stream::{EventSink, FlowControl};

const DEFAULT_IDLE_LOCK: Duration = Duration::from_secs(15 * 60);
/// A server that doesn't answer must not hold up the lock.
const CLOSE_PATIENCE: Duration = Duration::from_secs(2);
const MAX_IDLE_LOCK_MINUTES: u32 = 8 * 60;

pub(crate) struct ActiveVault {
    pub(crate) info: VaultInfo,
    pub(crate) unlocked: UnlockedVault,
    pub(crate) index: VaultIndex,
    pub(crate) auto_lock: AutoLock,
    /// What the built-in SSH agent serves, while it runs.
    #[cfg(unix)]
    pub(crate) agent_keys: Option<AgentKeys>,
}

#[cfg(unix)]
pub(crate) struct AgentKeys {
    ring: AgentKeyRing,
    /// The credentials it was filled from. Opening a key can take a while, so only a change does.
    from: Vec<(ItemId, u64)>,
}

impl ActiveVault {
    pub(crate) fn new(
        info: VaultInfo,
        unlocked: UnlockedVault,
        index: VaultIndex,
        auto_lock: AutoLock,
    ) -> Self {
        Self {
            info,
            unlocked,
            index,
            auto_lock,
            #[cfg(unix)]
            agent_keys: None,
        }
    }

    /// Fill `ring` with the keys of this vault, and keep it like that.
    #[cfg(unix)]
    pub(crate) fn serve_keys(&mut self, ring: AgentKeyRing) {
        self.agent_keys = Some(AgentKeys {
            ring,
            from: Vec::new(),
        });
        self.credentials_changed();
    }

    /// After anything that may have changed a credential: the agent must not go on signing with a
    /// key that was replaced or deleted.
    pub(crate) fn credentials_changed(&mut self) {
        #[cfg(unix)]
        if let Some(keys) = &mut self.agent_keys {
            let mut from: Vec<_> = self
                .index
                .credentials()
                .map(|(m, _)| (m.id, m.revision))
                .collect();
            from.sort_unstable();
            if from == keys.from {
                return;
            }
            let fresh = AgentKeyRing::new();
            for (_, cred) in self.index.credentials() {
                if let CredentialSecret::PrivateKey {
                    private_key,
                    passphrase,
                    ..
                } = &cred.secret
                {
                    let _ =
                        fresh.add_pem_key(cred.label.as_str(), private_key, passphrase.as_ref());
                }
            }
            keys.ring.replace_with(&fresh);
            keys.from = from;
        }
    }
}

pub(crate) struct SessionHandle {
    pub(crate) writer: ShellInput,
    pub(crate) session: Arc<Session>,
    pub(crate) flow: Arc<FlowControl>,
    /// Opened when its files are first looked at.
    pub(crate) sftp: Arc<tokio::sync::Mutex<Option<Arc<core_sftp::SftpClient>>>>,
}

pub(crate) struct ManagedTunnel {
    pub(crate) session_id: String,
    pub(crate) tunnel: ActiveTunnel,
}

pub(crate) struct StoreGuard<'a>(std::sync::MutexGuard<'a, Option<VaultStore>>);

impl std::ops::Deref for StoreGuard<'_> {
    type Target = VaultStore;

    fn deref(&self) -> &Self::Target {
        if let Some(store) = self.0.as_ref() {
            store
        } else {
            unreachable!("StoreGuard is only constructed after initializing the VaultStore")
        }
    }
}

/// When the vault locks by itself. The strict answer until the window has said otherwise.
#[derive(Clone, Copy)]
pub(crate) struct LockPolicy {
    idle: Duration,
    /// Also when the screen locks or the computer goes to sleep.
    pub(crate) with_screen: bool,
}

impl Default for LockPolicy {
    fn default() -> Self {
        Self {
            idle: DEFAULT_IDLE_LOCK,
            with_screen: true,
        }
    }
}

pub(crate) struct AppState {
    pub(crate) db_path: PathBuf,
    store: Mutex<Option<VaultStore>>,
    pub(crate) active: Mutex<Option<ActiveVault>>,
    pub(crate) sessions: Arc<AsyncMutex<HashMap<String, SessionHandle>>>,
    pub(crate) active_tunnels: Arc<AsyncMutex<HashMap<String, ManagedTunnel>>>,
    pub(crate) transfer_queue: AsyncMutex<TransferQueue>,
    pub(crate) auth_prompts: auth_prompt::PendingPrompts,
    pub(crate) offered_keys: guard::OfferedKeys,
    pub(crate) computers: sync::Computers,
    pub(crate) recordings: recording::Recordings,
    pub(crate) announced_keys: announced::AnnouncedKeys,
    pub(crate) message: message::Message,
    /// Counts how often the vault was locked, and wakes whoever has to stop then.
    pub(crate) locks: watch::Sender<u64>,
    lock_policy: Mutex<LockPolicy>,
    /// The connection to the server the vault syncs with. Held during a sync, so there is one at
    /// a time.
    pub(crate) sync_link: AsyncMutex<Option<sync_server::SyncLink>>,
    #[cfg(unix)]
    pub(crate) agent: AsyncMutex<Option<(SshAgentServer, AgentKeyRing)>>,
}

impl AppState {
    fn new(db_path: PathBuf) -> Self {
        Self {
            db_path,
            store: Mutex::new(None),
            active: Mutex::new(None),
            sessions: Arc::new(AsyncMutex::new(HashMap::new())),
            active_tunnels: Arc::new(AsyncMutex::new(HashMap::new())),
            transfer_queue: AsyncMutex::new(TransferQueue::new()),
            auth_prompts: auth_prompt::PendingPrompts::default(),
            offered_keys: guard::OfferedKeys::default(),
            computers: sync::Computers::default(),
            recordings: recording::Recordings::default(),
            announced_keys: announced::AnnouncedKeys::default(),
            message: message::Message::default(),
            locks: watch::Sender::new(0),
            lock_policy: Mutex::new(LockPolicy::default()),
            sync_link: AsyncMutex::new(None),
            #[cfg(unix)]
            agent: AsyncMutex::new(None),
        }
    }

    pub(crate) fn lock_count(&self) -> u64 {
        *self.locks.borrow()
    }

    pub(crate) fn lock_policy(&self) -> Result<LockPolicy, String> {
        self.lock_policy
            .lock()
            .map(|p| *p)
            .map_err(|_| "state lock poisoned".to_owned())
    }

    pub(crate) fn open_store(&self) -> Result<StoreGuard<'_>, String> {
        let mut guard = self
            .store
            .lock()
            .map_err(|_| "store lock poisoned".to_owned())?;
        if guard.is_none() {
            *guard = Some(VaultStore::open(&self.db_path).map_err(|e| e.to_string())?);
        }
        Ok(StoreGuard(guard))
    }

    /// Put the vault at `from` in place of our own database, which must not hold one.
    pub(crate) fn replace_empty_store(&self, from: &Path) -> Result<(), String> {
        if !self
            .open_store()?
            .list_vaults()
            .map_err(|e| e.to_string())?
            .is_empty()
        {
            return Err("this computer already has a vault".to_owned());
        }
        let mut guard = self
            .store
            .lock()
            .map_err(|_| "store lock poisoned".to_owned())?;
        // Opening and closing it writes anything SQLite still kept beside the file.
        drop(VaultStore::open(from).map_err(|e| e.to_string())?);
        *guard = None;
        let own = &self.db_path;
        let empty = own.with_extension("db.empty");
        std::fs::rename(own, &empty).map_err(|e| e.to_string())?;
        if let Err(e) = core_platform::move_vault(from, own) {
            let _ = std::fs::rename(&empty, own);
            return Err(e.to_string());
        }
        let _ = std::fs::remove_file(&empty);
        Ok(())
    }
}

/// Make `unlocked` the open vault.
/// `locks` is [`AppState::lock_count`] from before the key was computed, which takes a moment. If the
/// screen locked meanwhile, the vault stays closed.
pub(crate) fn open_vault(
    state: &AppState,
    locks: u64,
    info: VaultInfo,
    unlocked: UnlockedVault,
    items: Vec<(ItemMeta, ItemPayload)>,
) -> Result<(), String> {
    let policy = state.lock_policy()?;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    if state.lock_count() != locks {
        return Err("the vault was locked meanwhile".to_owned());
    }
    *guard = Some(ActiveVault::new(
        info,
        unlocked,
        VaultIndex::from_items(items),
        AutoLock::new(policy.idle, Instant::now()),
    ));
    Ok(())
}

pub(crate) async fn stop_tunnels_for_session(
    tunnels: &AsyncMutex<HashMap<String, ManagedTunnel>>,
    session_id: &str,
) -> usize {
    let mut guard = tunnels.lock().await;
    let to_remove: Vec<String> = guard
        .iter()
        .filter(|(_, m)| m.session_id == session_id)
        .map(|(id, _)| id.clone())
        .collect();
    let count = to_remove.len();
    for id in to_remove {
        if let Some(managed) = guard.remove(&id) {
            managed.tunnel.stop();
        }
    }
    count
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VaultStatusDto {
    exists: bool,
    unlocked: bool,
    vault_id: Option<String>,
    vault_name: Option<String>,
    keychain_enabled: bool,
    /// A vault from an older terminal app, offered when there is no other.
    old_vault: Option<String>,
    /// Only after joining from a folder: why that couldn't be written. The vault is open all the
    /// same, and the next sync tries again.
    not_written: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateVaultResponse {
    recovery_key: String,
    status: VaultStatusDto,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HostSummaryDto {
    id: String,
    /// Goes back with the form, so that it can't overwrite a change made since.
    revision: u64,
    label: String,
    hostname: String,
    port: u16,
    username: Option<String>,
    group_id: Option<String>,
    tags: Vec<String>,
    environment: Environment,
    credential_id: Option<String>,
    notes: Option<String>,
    jump_hosts: Vec<String>,
    osc52_clipboard: bool,
    confirm_multiline_paste: Option<bool>,
    should_confirm_multiline_paste: bool,
    tmux_auto_attach: Option<String>,
    prefer_mosh: bool,
    preferred_terminal: Option<String>,
    startup_command: Option<String>,
    os: Option<String>,
    icon: Option<String>,
    proxy: Option<String>,
    env: BTreeMap<String, String>,
    uplink: Option<String>,
    uplink_port: Option<String>,
    other_addresses: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HostInputDto {
    id: Option<String>,
    /// Of the host that was opened. Not needed for a new one.
    #[serde(default)]
    revision: Option<u64>,
    label: String,
    hostname: String,
    port: u16,
    username: Option<String>,
    group_id: Option<String>,
    tags: Vec<String>,
    environment: Environment,
    credential_id: Option<String>,
    notes: Option<String>,
    #[serde(default)]
    jump_hosts: Vec<String>,
    #[serde(default)]
    osc52_clipboard: bool,
    #[serde(default)]
    confirm_multiline_paste: Option<bool>,
    #[serde(default)]
    tmux_auto_attach: Option<String>,
    #[serde(default)]
    prefer_mosh: bool,
    #[serde(default)]
    preferred_terminal: Option<String>,
    #[serde(default)]
    startup_command: Option<String>,
    #[serde(default)]
    proxy: Option<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    uplink: Option<String>,
    #[serde(default)]
    uplink_port: Option<String>,
    #[serde(default)]
    other_addresses: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CredentialSummaryDto {
    id: String,
    /// Goes back with the form, so that it can't overwrite a change made since.
    revision: u64,
    label: String,
    username: Option<String>,
    method: &'static str,
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum NewCredentialInputDto {
    Password {
        label: String,
        username: Option<String>,
        password: String,
    },
    PrivateKey {
        label: String,
        username: Option<String>,
        #[serde(rename = "privateKey")]
        private_key: String,
        passphrase: Option<String>,
        #[serde(default)]
        certificate: Option<String>,
    },
    Agent {
        label: String,
        username: Option<String>,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct KnownHostSummaryDto {
    id: String,
    pattern: String,
    port: u16,
    algorithm: String,
    fingerprint: String,
    marker: KnownHostMarker,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum HostKeyIssueDto {
    #[serde(rename_all = "camelCase")]
    Unknown {
        hostname: String,
        port: u16,
        algorithm: String,
        fingerprint: String,
        public_key: String,
    },
    #[serde(rename_all = "camelCase")]
    Mismatch {
        hostname: String,
        port: u16,
        algorithm: String,
        known_fingerprints: Vec<String>,
        presented_fingerprint: String,
    },
    #[serde(rename_all = "camelCase")]
    Revoked {
        hostname: String,
        port: u16,
        fingerprint: String,
    },
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum ConnectResultDto {
    #[serde(rename_all = "camelCase")]
    Connected {
        session_id: String,
        host_fingerprint: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        safety: Option<SafetyDto>,
        /// `None` when saving was not requested.
        credential_saved: Option<bool>,
        mosh: bool,
        /// Something the user should know, such as why Mosh wasn't used.
        #[serde(skip_serializing_if = "Option::is_none")]
        notice: Option<String>,
    },
    /// The user dismissed a sign-in prompt.
    Cancelled,
    HostKeyIssue {
        issue: HostKeyIssueDto,
    },
    #[serde(rename_all = "camelCase")]
    Error {
        message: String,
        /// The stop that failed: the number of a jump host on the way, or how many there are for
        /// the server itself. All before it had answered. Missing if that isn't known.
        #[serde(skip_serializing_if = "Option::is_none")]
        failed_stop: Option<usize>,
        /// Trying again changes nothing until the user does something.
        needs_user: bool,
    },
}

impl ConnectResultDto {
    /// One that has nothing to do with the way there.
    fn error(message: impl Into<String>, needs_user: bool) -> Self {
        Self::Error {
            message: message.into(),
            failed_stop: None,
            needs_user,
        }
    }
}

/// How a connection to a server is protected, in the names SSH uses.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SafetyDto {
    key_exchange: String,
    quantum_safe: bool,
    cipher: String,
    host_key: String,
    /// Nobody in between can drop the first messages unnoticed.
    strict: bool,
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum TerminalEventDto {
    AuthPrompt {
        prompt: auth_prompt::AuthPromptDto,
    },
    /// Something was finished on the way from a password to a key.
    Step {
        step: &'static str,
    },
    /// The server proved that it has these keys too, or no longer has some that are saved.
    HostKeysAnnounced {
        id: String,
        hostname: String,
        new: Vec<announced::ShownKey>,
        gone: Vec<announced::ShownKey>,
    },
    /// The server still has a key that was revoked.
    HostKeyRevoked {
        hostname: String,
        fingerprint: String,
    },
    Exit {
        code: u32,
    },
    /// `lost` is true when the connection dropped, false when the shell ended by itself.
    Closed {
        reason: String,
        lost: bool,
    },
}

fn host_to_dto(meta: &ItemMeta, h: &Host) -> HostSummaryDto {
    HostSummaryDto {
        id: meta.id.to_string(),
        revision: meta.revision,
        label: h.label.to_string(),
        hostname: h.hostname.to_string(),
        port: h.port.get(),
        username: h.username.as_ref().map(ToString::to_string),
        group_id: h.group.map(|g| g.to_string()),
        tags: h.tags.iter().map(ToString::to_string).collect(),
        environment: h.environment.clone(),
        credential_id: h.credential.map(|c| c.to_string()),
        notes: h.notes.clone(),
        jump_hosts: h.jump_hosts.iter().map(ToString::to_string).collect(),
        osc52_clipboard: h.osc52_clipboard,
        confirm_multiline_paste: h.confirm_multiline_paste,
        should_confirm_multiline_paste: h.should_confirm_multiline_paste(),
        tmux_auto_attach: h.tmux_auto_attach.clone(),
        prefer_mosh: h.prefer_mosh,
        preferred_terminal: h.preferred_terminal.clone(),
        startup_command: h.startup_command.clone(),
        os: h.os.clone(),
        icon: h.icon.clone(),
        proxy: h.proxy.as_ref().map(ToString::to_string),
        env: h.env.clone(),
        uplink: h.uplink.map(|u| u.to_string()),
        uplink_port: h.uplink_port.clone(),
        other_addresses: h.other_addresses.iter().map(ToString::to_string).collect(),
    }
}

fn cred_to_dto(meta: &ItemMeta, c: &Credential) -> CredentialSummaryDto {
    CredentialSummaryDto {
        id: meta.id.to_string(),
        revision: meta.revision,
        label: c.label.to_string(),
        username: c.username.as_ref().map(ToString::to_string),
        method: c.secret.method(),
    }
}

impl VaultStatusDto {
    pub(crate) fn not_written(self, why: Option<String>) -> Self {
        Self {
            not_written: why,
            ..self
        }
    }
}

pub(crate) fn current_status(state: &AppState) -> Result<VaultStatusDto, String> {
    let guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    if let Some(active) = guard.as_ref() {
        return Ok(VaultStatusDto {
            exists: true,
            unlocked: true,
            vault_id: Some(active.info.id.to_string()),
            vault_name: Some(active.info.name.to_string()),
            keychain_enabled: false,
            old_vault: None,
            not_written: None,
        });
    }
    let store = state.open_store()?;
    let vaults = store.list_vaults().map_err(|e| e.to_string())?;
    if let Some(first) = vaults.first() {
        let (_, header) = store.get_vault(first.id).map_err(|e| e.to_string())?;
        Ok(VaultStatusDto {
            exists: true,
            unlocked: false,
            vault_id: Some(first.id.to_string()),
            vault_name: Some(first.name.to_string()),
            keychain_enabled: header.keychain_slot.is_some(),
            old_vault: None,
            not_written: None,
        })
    } else {
        Ok(VaultStatusDto {
            exists: false,
            unlocked: false,
            vault_id: None,
            vault_name: None,
            keychain_enabled: false,
            old_vault: core_platform::old_tui_vault().map(|p| p.display().to_string()),
            not_written: None,
        })
    }
}

/// The copied picture as PNG, or nothing. `WebKit` tells a page neither the picture nor that there
/// is one. Elsewhere the page gets it with the paste.
#[tauri::command]
async fn clipboard_picture(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<tauri::ipc::Response, String> {
    remote::must_be_open(&state)?;
    #[cfg(target_os = "linux")]
    let png = {
        let (send, png) = tokio::sync::oneshot::channel();
        app.run_on_main_thread(move || {
            gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).request_contents(
                &gtk::gdk::Atom::intern("image/png"),
                move |_, content| {
                    let _ = send.send(content.data());
                },
            );
        })
        .map_err(|e| e.to_string())?;
        // The program that copied it may hang, and it is the one that answers.
        tokio::time::timeout(std::time::Duration::from_secs(5), png)
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or("the program that copied it doesn't answer")?
    };
    #[cfg(not(target_os = "linux"))]
    let png = {
        let _ = app;
        Vec::new()
    };
    Ok(tauri::ipc::Response::new(png))
}

/// What the Paste button pastes. `WebKit` refuses the page text that another program copied, or
/// hands over an empty one. `None` where the page can read it by itself.
#[tauri::command]
async fn clipboard_text(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    remote::must_be_open(&state)?;
    clipboard_now(&app).await
}

/// The copied text. `None` where only the page can read it.
pub(crate) async fn clipboard_now(app: &tauri::AppHandle) -> Result<Option<String>, String> {
    #[cfg(target_os = "linux")]
    {
        let (send, text) = tokio::sync::oneshot::channel();
        app.run_on_main_thread(move || {
            gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).request_text(move |_, text| {
                let _ = send.send(text.unwrap_or_default().to_owned());
            });
        })
        .map_err(|e| e.to_string())?;
        // The program that copied it may hang, and it is the one that answers.
        let text = tokio::time::timeout(std::time::Duration::from_secs(2), text).await;
        match text {
            Ok(Ok(text)) => Ok(Some(text)),
            _ => Err("the program that copied it doesn't answer".to_owned()),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        Ok(None)
    }
}

/// Empty the clipboard. The clipboard history of the desktop is out of reach.
#[cfg_attr(not(target_os = "linux"), allow(clippy::unnecessary_wraps))]
pub(crate) fn clear_clipboard(app: &tauri::AppHandle) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    app.run_on_main_thread(|| {
        gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text("");
    })
    .map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "linux"))]
    let _ = app;
    Ok(())
}

/// Open a link the user clicked in a terminal.
#[tauri::command(async)]
fn link_open(url: String) -> Result<(), String> {
    core_platform::open_web_link(&url).map_err(|e| e.to_string())
}

#[tauri::command]
async fn vault_status(
    state: State<'_, AppState>,
    chosen: State<'_, vaults::Chosen>,
) -> Result<VaultStatusDto, String> {
    let with_screen = state.lock_policy()?.with_screen;
    let due = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?
        .as_mut()
        .is_some_and(|a| {
            if with_screen {
                a.auto_lock
                    .notice_sleep(Instant::now(), std::time::SystemTime::now());
            }
            a.auto_lock.should_lock(Instant::now())
        });
    if due {
        lock_now(&state).await?;
    }
    let status = current_status(&state)?;
    // The old vault of `acorn-tui` belongs to the usual vault, not into "Work".
    let old_vault = status.old_vault.filter(|_| chosen.usual());
    Ok(VaultStatusDto {
        old_vault,
        ..status
    })
}

#[tauri::command(async)]
fn vault_create(
    state: State<'_, AppState>,
    name: String,
    master_password: String,
) -> Result<CreateVaultResponse, String> {
    let recovery_key = create_first_vault(&state, name, &SecretString::from(master_password))?;
    Ok(CreateVaultResponse {
        recovery_key: recovery_key.to_crockford().expose_secret().to_owned(),
        status: current_status(&state)?,
    })
}

/// Only one vault can be opened, so a second one would never be seen again. `acorn-tui` may have
/// made one while the first page was open.
fn create_first_vault(
    state: &AppState,
    name: String,
    password: &SecretString,
) -> Result<RecoveryKey, String> {
    check_new_password(password).map_err(|e| e.to_string())?;
    let locks = state.lock_count();
    let info = VaultInfo {
        id: VaultId::new(),
        name: Label::new(name).map_err(|e| e.to_string())?,
        created_at: Timestamp::now(),
    };
    let (header, unlocked, recovery_key) =
        create_vault(info.id, password, KdfParams::default()).map_err(|e| e.to_string())?;
    let store = state.open_store()?;
    if !store.list_vaults().map_err(|e| e.to_string())?.is_empty() {
        return Err("this computer already has a vault".to_owned());
    }
    store
        .create_vault(&info, &header)
        .map_err(|e| e.to_string())?;
    drop(store);
    if let Err(e) = open_vault(state, locks, info, unlocked, Vec::new()) {
        // The vault exists, and its recovery key is shown only now.
        tracing::warn!(error = %e, "the new vault stays locked");
    }
    Ok(recovery_key)
}

#[tauri::command(async)]
fn vault_unlock(
    state: State<'_, AppState>,
    master_password: String,
) -> Result<VaultStatusDto, String> {
    let password = SecretString::from(master_password);
    unlock(&state, |header| unlock_with_password(header, &password))?;
    current_status(&state)
}

#[tauri::command(async)]
fn vault_unlock_recovery(
    state: State<'_, AppState>,
    recovery_key: String,
) -> Result<VaultStatusDto, String> {
    let key = RecoveryKey::from_crockford(&recovery_key).map_err(|e| e.to_string())?;
    unlock(&state, |header| unlock_with_recovery(header, &key))?;
    current_status(&state)
}

fn unlock(
    state: &AppState,
    with: impl FnOnce(&VaultHeader) -> Result<UnlockedVault, VaultError>,
) -> Result<(), String> {
    let locks = state.lock_count();
    let store = state.open_store()?;
    let vaults = store.list_vaults().map_err(|e| e.to_string())?;
    let first = vaults.first().ok_or_else(|| "no vault exists".to_owned())?;
    let (info, header) = store.get_vault(first.id).map_err(|e| e.to_string())?;
    let unlocked = with(&header).map_err(|e| e.to_string())?;
    let items = store.list_items(&unlocked).map_err(|e| e.to_string())?;
    // Everything else locks the vault first and the store second.
    drop(store);
    open_vault(state, locks, info, unlocked, items)
}

/// Change the master password of the open vault. `current` is the present one or, for somebody who
/// forgot it, the recovery key.
#[tauri::command(async)]
fn vault_change_password(
    state: State<'_, AppState>,
    current: String,
    new_password: String,
) -> Result<(), String> {
    let (current, new) = (
        SecretString::from(current),
        SecretString::from(new_password),
    );
    change_header(&state, |header| {
        replace_password(header, &current, &new).map(|header| (header, ()))
    })
}

/// Make a new recovery key for the open vault and return it. The old one no longer works then.
#[tauri::command(async)]
fn vault_renew_recovery_key(
    state: State<'_, AppState>,
    master_password: String,
) -> Result<String, String> {
    let password = SecretString::from(master_password);
    let key = change_header(&state, |header| renew_recovery_key(header, &password))?;
    Ok(key.to_crockford().expose_secret().to_owned())
}

/// Replace the header of the open vault. The store stays locked meanwhile, so a sync can't put
/// something else there in between. It is one write: a crash leaves the old header or the new.
fn change_header<T>(
    state: &AppState,
    change: impl FnOnce(&VaultHeader) -> Result<(VaultHeader, T), VaultError>,
) -> Result<T, String> {
    let id = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?
        .as_ref()
        .map(|active| active.info.id)
        .ok_or_else(|| "vault is locked".to_owned())?;
    let store = state.open_store()?;
    let (_, header) = store.get_vault(id).map_err(|e| e.to_string())?;
    let (header, result) = change(&header).map_err(|e| e.to_string())?;
    store.update_header(&header).map_err(|e| e.to_string())?;
    Ok(result)
}

#[tauri::command]
async fn vault_lock(state: State<'_, AppState>) -> Result<VaultStatusDto, String> {
    lock_now(&state).await?;
    current_status(&state)
}

/// Forget the vault key and end everything that was opened with it.
pub(crate) async fn lock_now(state: &AppState) -> Result<(), String> {
    {
        let mut guard = state
            .active
            .lock()
            .map_err(|_| "state lock poisoned".to_owned())?;
        *guard = None;
        // While the guard is held: whoever reads the vault knows whether it was before or after.
        state.locks.send_modify(|n| *n += 1);
    }
    state.auth_prompts.cancel_all();
    state.offered_keys.clear();
    state.computers.clear();
    state.recordings.stop_all();
    state.announced_keys.clear();
    state.message.clear();
    sync_server::drop_link(state);
    #[cfg(unix)]
    if let Some((server, ring)) = state.agent.lock().await.take() {
        ring.clear();
        drop(server);
    }
    for (_, managed) in state.active_tunnels.lock().await.drain() {
        managed.tunnel.stop();
    }
    let sessions: Vec<_> = state.sessions.lock().await.drain().collect();
    for (_, handle) in sessions {
        handle.flow.release();
        // Not only the terminal: a copy that is still running holds the connection open.
        tokio::spawn(tokio::time::timeout(CLOSE_PATIENCE, async move {
            tokio::join!(handle.writer.close(), handle.session.close())
        }));
    }
    Ok(())
}

/// When to lock without being asked. It counts for the open vault and for the next one.
#[tauri::command]
fn vault_auto_lock(
    state: State<'_, AppState>,
    minutes: u32,
    with_screen: bool,
) -> Result<(), String> {
    let idle = Duration::from_secs(u64::from(minutes.clamp(1, MAX_IDLE_LOCK_MINUTES)) * 60);
    *state
        .lock_policy
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())? = LockPolicy { idle, with_screen };
    if let Some(active) = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?
        .as_mut()
    {
        active.auto_lock.set_idle_timeout(idle);
    }
    Ok(())
}

/// Marks the window in the taskbar or dock until it is opened.
#[tauri::command]
fn window_attention(window: tauri::WebviewWindow) -> Result<(), String> {
    window
        .request_user_attention(Some(tauri::UserAttentionType::Informational))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn vault_touch(state: State<'_, AppState>) -> Result<(), String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    if let Some(active) = guard.as_mut() {
        active.auto_lock.touch(Instant::now());
    }
    Ok(())
}

#[tauri::command(async)]
fn hosts_list(state: State<'_, AppState>) -> Result<Vec<HostSummaryDto>, String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    sync::reload_if_changed(&state, active)?;
    Ok(active
        .index
        .hosts()
        .map(|(m, h)| host_to_dto(m, h))
        .collect())
}

#[tauri::command(async)]
fn hosts_save(state: State<'_, AppState>, input: HostInputDto) -> Result<HostSummaryDto, String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    sync::reload_if_changed(&state, active)?;
    let mut host = Host::new(
        Label::new(input.label).map_err(|e| e.to_string())?,
        Hostname::new(input.hostname).map_err(|e| e.to_string())?,
    );
    host.port = Port::new(input.port).map_err(|e| e.to_string())?;
    host.username = input
        .username
        .map(Username::new)
        .transpose()
        .map_err(|e| e.to_string())?;
    host.group = input
        .group_id
        .map(|s| s.parse::<ItemId>())
        .transpose()
        .map_err(|e| e.to_string())?;
    for t in input.tags {
        host.tags.insert(Tag::new(t).map_err(|e| e.to_string())?);
    }
    host.environment = input.environment;
    host.credential = input
        .credential_id
        .map(|s| s.parse::<ItemId>())
        .transpose()
        .map_err(|e| e.to_string())?;
    host.notes = input.notes;
    for j in input.jump_hosts {
        let jid: ItemId = j
            .parse()
            .map_err(|e: core_domain::ValidationError| e.to_string())?;
        host.jump_hosts.push(jid);
    }
    host.osc52_clipboard = input.osc52_clipboard;
    host.confirm_multiline_paste = input.confirm_multiline_paste;
    host.tmux_auto_attach = input
        .tmux_auto_attach
        .map(|n| tmux_session_name(&n))
        .transpose()?;
    host.prefer_mosh = input.prefer_mosh;
    host.preferred_terminal = input.preferred_terminal;
    host.startup_command = input
        .startup_command
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty());
    host.proxy = input
        .proxy
        .filter(|p| !p.trim().is_empty())
        .map(|p| p.parse())
        .transpose()
        .map_err(|_| {
            "Write the proxy as socks5://host:port or http://host:port, without a password."
                .to_owned()
        })?;
    host.env = input.env;
    host.icon = input.icon;
    host.other_addresses = addresses::others(input.other_addresses, &host.hostname)?;
    let own = input.id.as_deref().and_then(|id| id.parse().ok());
    place::set(&mut host, own, input.uplink.as_deref(), input.uplink_port)?;
    // The form doesn't know what the server said about itself. Another server has to say it again.
    host.os = input
        .id
        .as_ref()
        .and_then(|id| active.index.host(id.parse().ok()?))
        .filter(|(_, old)| old.hostname == host.hostname && old.port == host.port)
        .and_then(|(_, old)| old.os.clone());
    host.validate().map_err(|e| e.to_string())?;

    let meta = if let Some(id_str) = input.id {
        let id: ItemId = id_str
            .parse()
            .map_err(|e: core_domain::ValidationError| e.to_string())?;
        let old = active.index.host(id);
        if let Some((_, old)) = old {
            host.newer = old.newer.clone();
        }
        sync::after(old.map(|(m, _)| m), input.revision)?
    } else {
        ItemMeta::new(active.info.id, ItemKind::Host)
    };

    let store = state.open_store()?;
    let payload = ItemPayload::Host(host.clone());
    store
        .put_item(&active.unlocked, &meta, &payload)
        .map_err(|e| sync::explain(&store, active, &e))?;
    active.index.insert(meta, payload);

    // Changing a custom environment's colour or guard changes it for every host in it.
    if let Environment::Custom(env) = &host.environment {
        let stale: Vec<(ItemMeta, Host)> = active
            .index
            .hosts()
            .filter(|(_, h)| {
                matches!(&h.environment, Environment::Custom(e) if e.name() == env.name() && e != env)
            })
            .map(|(m, h)| (m.bumped(), h.clone()))
            .collect();
        for (meta, mut other) in stale {
            other.environment = host.environment.clone();
            let payload = ItemPayload::Host(other);
            store
                .put_item(&active.unlocked, &meta, &payload)
                .map_err(|e| {
                    let _ = sync::reload(&store, active);
                    format!("The host was saved, but not the environment of every other host: {e}")
                })?;
            active.index.insert(meta, payload);
        }
    }
    Ok(host_to_dto(&meta, &host))
}

#[tauri::command(async)]
fn hosts_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let item_id: ItemId = id
        .parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())?;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    let (meta, _) = active
        .index
        .host(item_id)
        .ok_or_else(|| "host not found".to_owned())?;
    let meta = *meta;
    let store = state.open_store()?;
    store
        .delete_item(active.info.id, &meta)
        .map_err(|e| sync::explain(&store, active, &e))?;
    active.index.remove(item_id);
    Ok(())
}

#[tauri::command]
fn credentials_list(state: State<'_, AppState>) -> Result<Vec<CredentialSummaryDto>, String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    sync::reload_if_changed(&state, active)?;
    Ok(active
        .index
        .credentials()
        .map(|(m, c)| cred_to_dto(m, c))
        .collect())
}

fn credential_from(input: NewCredentialInputDto) -> Result<Credential, String> {
    let (label, username, secret) = match input {
        NewCredentialInputDto::Password {
            label,
            username,
            password,
        } => (
            label,
            username,
            CredentialSecret::Password {
                password: SecretString::from(password),
            },
        ),
        NewCredentialInputDto::PrivateKey {
            label,
            username,
            private_key,
            passphrase,
            certificate,
        } => {
            let private_key = SecretString::from(private_key);
            let passphrase = passphrase.map(SecretString::from);
            let certificate = certificate
                .map(|c| c.trim().to_owned())
                .filter(|c| !c.is_empty());
            // Said now, not when a server is needed.
            core_ssh::check_private_key(&private_key, passphrase.as_ref()).map_err(
                |problem| match problem {
                    KeyProblem::NeedsPassphrase => "This key has a passphrase. Enter it too.",
                    KeyProblem::WrongPassphrase => "The passphrase doesn't open this key.",
                    KeyProblem::SecurityKey => {
                        "This file belongs to a hardware security key. Add the key to the SSH agent \
                         of this computer, and choose SSH agent here."
                    }
                    KeyProblem::Unreadable => {
                        "This is not a private key Acorn can read. Copy the whole file, from the \
                         first line with BEGIN to the last with END."
                    }
                },
            )?;
            if let Some(c) = &certificate {
                core_ssh::check_certificate(c, &private_key, passphrase.as_ref())?;
            }
            let secret = CredentialSecret::PrivateKey {
                private_key,
                passphrase,
                certificate,
            };
            (label, username, secret)
        }
        NewCredentialInputDto::Agent { label, username } => {
            (label, username, CredentialSecret::Agent)
        }
    };
    Ok(Credential {
        label: Label::new(label).map_err(|e| e.to_string())?,
        username: username
            .map(Username::new)
            .transpose()
            .map_err(|e| e.to_string())?,
        secret,
        replaces: None,
        newer: core_domain::Newer::default(),
    })
}

#[tauri::command(async)]
fn credentials_create(
    state: State<'_, AppState>,
    input: NewCredentialInputDto,
) -> Result<CredentialSummaryDto, String> {
    let cred = credential_from(input)?;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    let meta = ItemMeta::new(active.info.id, ItemKind::Credential);
    let store = state.open_store()?;
    let payload = ItemPayload::Credential(cred.clone());
    store
        .put_item(&active.unlocked, &meta, &payload)
        .map_err(|e| sync::explain(&store, active, &e))?;
    active.index.insert(meta, payload);
    active.credentials_changed();
    Ok(cred_to_dto(&meta, &cred))
}

/// Give a credential another name and username, and with `input` another secret. The secret that is
/// there never goes to the page, so the form can't send it back: without `input` it stays.
#[tauri::command(async)]
fn credentials_update(
    state: State<'_, AppState>,
    id: String,
    revision: u64,
    label: String,
    username: Option<String>,
    input: Option<NewCredentialInputDto>,
) -> Result<CredentialSummaryDto, String> {
    let secret = input.map(credential_from).transpose()?.map(|c| c.secret);
    update_credential(&state, (&id, revision), label, username, secret)
}

fn update_credential(
    state: &AppState,
    (id, revision): (&str, u64),
    label: String,
    username: Option<String>,
    secret: Option<CredentialSecret>,
) -> Result<CredentialSummaryDto, String> {
    let id: ItemId = id
        .parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())?;
    let label = Label::new(label).map_err(|e| e.to_string())?;
    let username = username
        .map(Username::new)
        .transpose()
        .map_err(|e| e.to_string())?;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    sync::reload_if_changed(state, active)?;
    let now = active.index.credential(id);
    let meta = sync::after(now.map(|(m, _)| m), Some(revision))?;
    let (_, old) = now.ok_or_else(|| "credential not found".to_owned())?;
    let cred = Credential {
        label,
        username,
        secret: secret.unwrap_or_else(|| old.secret.clone()),
        replaces: old.replaces,
        newer: old.newer.clone(),
    };
    let store = state.open_store()?;
    let payload = ItemPayload::Credential(cred.clone());
    store
        .put_item(&active.unlocked, &meta, &payload)
        .map_err(|e| sync::explain(&store, active, &e))?;
    active.index.insert(meta, payload);
    active.credentials_changed();
    Ok(cred_to_dto(&meta, &cred))
}

/// Hosts that used it keep their link to nothing: they ask how to sign in, and never take another
/// credential by themselves.
#[tauri::command(async)]
fn credentials_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    delete_credential(&state, &id)
}

fn delete_credential(state: &AppState, id: &str) -> Result<(), String> {
    let id: ItemId = id
        .parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())?;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    let (meta, _) = active
        .index
        .credential(id)
        .ok_or_else(|| "credential not found".to_owned())?;
    let meta = *meta;
    let store = state.open_store()?;
    store
        .delete_item(active.info.id, &meta)
        .map_err(|e| sync::explain(&store, active, &e))?;
    active.index.remove(id);
    active.credentials_changed();
    Ok(())
}

#[tauri::command]
fn known_hosts_list(state: State<'_, AppState>) -> Result<Vec<KnownHostSummaryDto>, String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    sync::reload_if_changed(&state, active)?;
    Ok(active
        .index
        .known_hosts()
        .map(|(m, k)| KnownHostSummaryDto {
            id: m.id.to_string(),
            pattern: k.pattern.clone(),
            port: k.port.get(),
            algorithm: k.algorithm.clone(),
            fingerprint: fingerprint_sha256_base64(&k.public_key)
                .unwrap_or_else(|| "invalid".to_owned()),
            marker: k.marker,
        })
        .collect())
}

#[tauri::command]
fn known_hosts_trust(
    state: State<'_, AppState>,
    hostname: String,
    port: u16,
    algorithm: String,
    public_key: String,
) -> Result<(), String> {
    let kh = state
        .offered_keys
        .take(&hostname, port, &algorithm, &public_key)
        .ok_or_else(|| "no server has shown this key; connect again".to_owned())?;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    let meta = ItemMeta::new(active.info.id, ItemKind::KnownHost);
    let store = state.open_store()?;
    let payload = ItemPayload::KnownHost(kh);
    store
        .put_item(&active.unlocked, &meta, &payload)
        .map_err(|e| sync::explain(&store, active, &e))?;
    active.index.insert(meta, payload);
    Ok(())
}

#[tauri::command]
fn known_hosts_remove(
    state: State<'_, AppState>,
    hostname: String,
    port: u16,
) -> Result<(), String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    let matches: Vec<ItemMeta> = active
        .index
        .known_hosts()
        .filter(|(_, k)| k.pattern == hostname && k.port.get() == port)
        .map(|(m, _)| *m)
        .collect();
    if matches.is_empty() {
        return Err(format!(
            "The vault has no key for {hostname}:{port}. The old key is in ~/.ssh/known_hosts, or \
             belongs to another address of this server: see Keychain."
        ));
    }
    let store = state.open_store()?;
    for m in matches {
        store
            .delete_item(active.info.id, &m)
            .map_err(|e| sync::explain(&store, active, &e))?;
        active.index.remove(m.id);
    }
    Ok(())
}

/// `host` is a completed one.
fn auth_of(index: &VaultIndex, host: &Host) -> Vec<AuthMethod> {
    AuthMethod::of_host(
        host.credential
            .map(|id| index.credential(id).map(|(_, c)| c)),
    )
}

fn load_user_known_hosts() -> KnownHostsFile {
    let Some(home) = user_home() else {
        return KnownHostsFile::empty();
    };
    KnownHostsFile::load(&home.join(".ssh").join("known_hosts"))
}

/// How a host wants its terminal opened.
#[derive(Default)]
struct TerminalOptions {
    tmux: Option<String>,
    startup: Option<String>,
    mosh: bool,
    ssh: SshConfig,
}

/// Connect, unless the vault is locked before that is done. Then the credentials are dropped at
/// once. `locked` has to come from the moment they were read.
#[allow(clippy::too_many_arguments)]
async fn run_connect(
    state: &AppState,
    mut locked: watch::Receiver<u64>,
    host_id: Option<ItemId>,
    terminal: TerminalOptions,
    target: ConnectTarget,
    trust: TrustSnapshot,
    size: (u32, u32),
    on_event: Channel<InvokeResponseBody>,
) -> ConnectResultDto {
    let still_open = locked.clone();
    let connect = open_session(
        state, still_open, host_id, terminal, target, trust, size, on_event,
    );
    tokio::select! {
        biased;
        _ = locked.changed() => was_locked(),
        result = connect => result,
    }
}

fn was_locked() -> ConnectResultDto {
    ConnectResultDto::error("the vault was locked", true)
}

#[allow(clippy::too_many_arguments)]
async fn open_session(
    state: &AppState,
    locked: watch::Receiver<u64>,
    host_id: Option<ItemId>,
    terminal: TerminalOptions,
    target: ConnectTarget,
    trust: TrustSnapshot,
    (cols, rows): (u32, u32),
    on_event: Channel<InvokeResponseBody>,
) -> ConnectResultDto {
    let sink = EventSink::new(on_event);
    let prompter = auth_prompt::ChannelPrompter::new(
        state.auth_prompts.clone(),
        sink.clone(),
        host_id.is_some(),
    );
    let stop = AtomicUsize::new(0);
    let connecting = connect_interactive_at(&target, &trust, &terminal.ssh, &prompter, &stop);
    let session = match connecting.await {
        Ok(s) => s,
        Err(ConnectError::HostKeyRejected(rej)) => {
            // Only a key of an unknown server: one that changed can't be trusted from here.
            if let Ok(Some(key)) = rej.into_trusted_known_host(Timestamp::now()) {
                state.offered_keys.offer(key);
            }
            let issue = match rej.decision {
                HostKeyDecision::Unknown {
                    fingerprint,
                    algorithm,
                } => HostKeyIssueDto::Unknown {
                    hostname: rej.host.to_string(),
                    port: rej.port.get(),
                    algorithm,
                    fingerprint,
                    public_key: rej.public_key,
                },
                HostKeyDecision::Mismatch {
                    known_fingerprints,
                    presented_fingerprint,
                    algorithm,
                } => HostKeyIssueDto::Mismatch {
                    hostname: rej.host.to_string(),
                    port: rej.port.get(),
                    algorithm,
                    known_fingerprints,
                    presented_fingerprint,
                },
                HostKeyDecision::Revoked { fingerprint } => HostKeyIssueDto::Revoked {
                    hostname: rej.host.to_string(),
                    port: rej.port.get(),
                    fingerprint,
                },
                HostKeyDecision::Trusted => {
                    return ConnectResultDto::error("unexpected trusted rejection", true);
                }
            };
            return ConnectResultDto::HostKeyIssue { issue };
        }
        Err(ConnectError::AuthCancelled) => return ConnectResultDto::Cancelled,
        Err(e) => {
            return ConnectResultDto::Error {
                message: e.to_string(),
                failed_stop: Some(stop.into_inner()),
                needs_user: e.needs_user(),
            };
        }
    };

    let credential_saved = match (host_id, prompter.password_to_save()) {
        (Some(id), Some(password)) => {
            let saved =
                auth_prompt::save_host_password(state, id, target.username.clone(), password);
            if let Err(e) = &saved {
                tracing::warn!("could not save the password: {e}");
            }
            Some(saved.is_ok())
        }
        _ => None,
    };

    let negotiated = session.negotiated_info();
    let safety = negotiated.as_ref().map(|i| SafetyDto {
        key_exchange: i.kex.clone(),
        quantum_safe: i.quantum_safe(),
        cipher: i.cipher.clone(),
        host_key: i.host_key_alg.clone(),
        strict: i.strict_kex,
    });
    let host_fingerprint = negotiated.map(|i| i.host_fingerprint).unwrap_or_default();
    let mut notice = None;
    let mut over_mosh = None;
    if terminal.mosh {
        // Mosh speaks UDP, which these proxies don't carry.
        let opened = if terminal.ssh.proxy.is_some() {
            Err("Mosh can't go through a proxy, so this session uses SSH.".to_owned())
        } else {
            mosh::open(&session, &target, cols, rows).await
        };
        match opened {
            Ok(opened) => over_mosh = Some(opened),
            Err(why) => notice = Some(why),
        }
    }
    let is_mosh = over_mosh.is_some();
    let (writer, events) = if let Some(opened) = over_mosh {
        opened
    } else {
        let pty = PtyRequest {
            term: "xterm-256color".to_owned(),
            cols,
            rows,
        };
        match session.open_shell(pty).await {
            Ok(shell) => {
                let (writer, events) = shell.into_parts();
                (ShellInput::Ssh(writer), events)
            }
            Err(e) => {
                return ConnectResultDto::error(e.to_string(), false);
            }
        }
    };
    if let Some(name) = terminal.tmux {
        // The name is checked, so it needs no quoting. The leading space keeps it out of
        // most shell histories. Without tmux on the server, the plain shell stays.
        let _ = writer
            .write(format!(" tmux new-session -A -s {name}\r").as_bytes())
            .await;
    } else if let Some(command) = terminal.startup {
        let _ = writer.write(format!("{command}\r").as_bytes()).await;
    }
    let session = Arc::new(session);
    let flow = Arc::new(FlowControl::default());
    let session_id = Uuid::now_v7().to_string();
    let mut sessions = state.sessions.lock().await;
    // The lock empties this list after it has counted itself, so nothing slips through.
    if locked.has_changed().unwrap_or(true) {
        return was_locked();
    }
    sessions.insert(
        session_id.clone(),
        SessionHandle {
            writer,
            session: Arc::clone(&session),
            flow: Arc::clone(&flow),
            sftp: Arc::default(),
        },
    );
    drop(sessions);

    let sessions_ref = Arc::clone(&state.sessions);
    announced::listen(
        state.announced_keys.clone(),
        Arc::clone(&session),
        &target,
        trust,
        locked,
        sink.clone(),
    );
    let tunnels_ref = Arc::clone(&state.active_tunnels);
    let sid_for_task = session_id.clone();
    tokio::spawn(async move {
        let _keep_session = session;
        stream::pump(events, sink, flow).await;
        // Session ended: remove dead session and tear down any bound tunnels (B8).
        sessions_ref.lock().await.remove(&sid_for_task);
        let _ = stop_tunnels_for_session(&tunnels_ref, &sid_for_task).await;
    });

    ConnectResultDto::Connected {
        session_id,
        host_fingerprint,
        safety,
        credential_saved,
        mosh: is_mosh,
        notice,
    }
}

/// Everything needed to connect to a server of the vault, what its group sets included.
pub(crate) fn way_to(
    active: &ActiveVault,
    item_id: ItemId,
) -> Result<(Host, ConnectTarget, TrustSnapshot, SshConfig), String> {
    let host = active
        .index
        .complete_host(item_id)
        .ok_or_else(|| "host not found".to_owned())?;
    let auth = auth_of(&active.index, &host);
    let username = host
        .username
        .clone()
        .or_else(|| {
            std::env::var("USER")
                .ok()
                .and_then(|u| Username::new(u).ok())
        })
        .ok_or_else(|| "username required".to_owned())?;
    let mut visited = BTreeSet::new();
    visited.insert(item_id);
    let mut jump_chain = Vec::new();
    for jump_id in &host.jump_hosts {
        collect_jump_hops(&active.index, *jump_id, &mut visited, &mut jump_chain)?;
    }
    let target = ConnectTarget {
        host: addresses::address_of(item_id, &host),
        port: host.port,
        username,
        auth,
        jump_chain,
    };
    let vault_kh: Vec<KnownHost> = active.index.known_hosts().map(|(_, k)| k.clone()).collect();
    // Only of the hosts on this way: two networks may both have a 192.168.1.10.
    let on_the_way: Vec<(ItemId, Host)> = visited
        .iter()
        .filter_map(|id| Some((*id, active.index.complete_host(*id)?)))
        .collect();
    let trust =
        TrustSnapshot::new(vault_kh, load_user_known_hosts()).with_addresses_of(&on_the_way);
    let ssh = SshConfig {
        proxy: first_proxy(&host, |id| active.index.complete_host(id)),
        env: host.env.clone(),
        ..agent_choice::ssh_config()
    };
    Ok((host, target, trust, ssh))
}

#[tauri::command]
async fn ssh_connect_host(
    state: State<'_, AppState>,
    host_id: String,
    cols: u32,
    rows: u32,
    on_event: Channel<InvokeResponseBody>,
) -> Result<ConnectResultDto, String> {
    let item_id: ItemId = host_id
        .parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())?;
    let (target, trust, terminal, locked) = {
        let mut guard = state
            .active
            .lock()
            .map_err(|_| "state lock poisoned".to_owned())?;
        let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
        // A key may have been revoked or a password changed in `acorn-tui`.
        sync::reload_if_changed(&state, active)?;
        let (host, target, trust, ssh) = way_to(active, item_id)?;
        let terminal = TerminalOptions {
            tmux: host
                .tmux_auto_attach
                .as_deref()
                .and_then(|n| tmux_session_name(n).ok()),
            startup: host.startup_command.clone(),
            mosh: host.prefer_mosh,
            ssh,
        };
        (target, trust, terminal, state.locks.subscribe())
    };
    Ok(run_connect(
        &state,
        locked,
        Some(item_id),
        terminal,
        target,
        trust,
        (cols, rows),
        on_event,
    )
    .await)
}

/// tmux itself rejects `.` and `:`, and this is typed into a shell, so allow only plain names.
fn tmux_session_name(name: &str) -> Result<String, String> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if ok {
        Ok(name.to_owned())
    } else {
        Err("tmux session names can only use letters, digits, - and _".to_owned())
    }
}

#[tauri::command]
async fn ssh_quick_connect(
    state: State<'_, AppState>,
    target: String,
    cols: u32,
    rows: u32,
    on_event: Channel<InvokeResponseBody>,
) -> Result<ConnectResultDto, String> {
    let parsed = QuickConnect::parse(&target).map_err(|e| e.to_string())?;
    let username = parsed
        .username
        .or_else(|| {
            std::env::var("USER")
                .ok()
                .and_then(|u| Username::new(u).ok())
        })
        .ok_or_else(|| "username required".to_owned())?;
    let (trust, locked) = {
        let mut guard = state
            .active
            .lock()
            .map_err(|_| "state lock poisoned".to_owned())?;
        let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
        // A key may have been revoked or a password changed in `acorn-tui`.
        sync::reload_if_changed(&state, active)?;
        let vault_kh: Vec<KnownHost> = active.index.known_hosts().map(|(_, k)| k.clone()).collect();
        let trust = TrustSnapshot::new(vault_kh, load_user_known_hosts());
        (trust, state.locks.subscribe())
    };
    let connect_target = ConnectTarget {
        host: parsed.hostname,
        port: parsed.port,
        username,
        auth: vec![AuthMethod::agent()],
        jump_chain: Vec::new(),
    };
    let terminal = TerminalOptions::default();
    Ok(run_connect(
        &state,
        locked,
        None,
        terminal,
        connect_target,
        trust,
        (cols, rows),
        on_event,
    )
    .await)
}

/// Keystrokes and pastes: raw bytes in the body, the session id in a header.
#[tauri::command]
async fn ssh_write(state: State<'_, AppState>, request: Request<'_>) -> Result<(), String> {
    let session_id = request
        .headers()
        .get("session")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| "session missing".to_owned())?;
    let data = match request.body() {
        InvokeBody::Raw(bytes) => bytes.clone(),
        // Tauri's fallback transport can only carry JSON.
        InvokeBody::Json(v) => serde_json::from_value(v.clone()).map_err(|e| e.to_string())?,
    };
    let writer = {
        let sessions = state.sessions.lock().await;
        sessions
            .get(session_id)
            .map(|h| h.writer.clone())
            .ok_or_else(|| "session not found".to_owned())?
    };
    writer.write(&data).await
}

/// The webview has drawn `bytes` of output (see [`stream`]).
#[tauri::command]
async fn ssh_ack(
    state: State<'_, AppState>,
    session_id: String,
    bytes: usize,
) -> Result<(), String> {
    if let Some(h) = state.sessions.lock().await.get(&session_id) {
        h.flow.ack(bytes);
    }
    Ok(())
}

#[tauri::command]
async fn ssh_resize(
    state: State<'_, AppState>,
    session_id: String,
    cols: u32,
    rows: u32,
) -> Result<(), String> {
    let writer = {
        let sessions = state.sessions.lock().await;
        sessions
            .get(&session_id)
            .map(|h| h.writer.clone())
            .ok_or_else(|| "session not found".to_owned())?
    };
    writer.resize(cols, rows).await
}

#[tauri::command]
async fn ssh_disconnect(state: State<'_, AppState>, session_id: String) -> Result<(), String> {
    let handle = state.sessions.lock().await.remove(&session_id);
    let _ = stop_tunnels_for_session(&state.active_tunnels, &session_id).await;
    if let Some(h) = handle {
        h.flow.release();
        let _ = h.writer.close().await;
    }
    Ok(())
}

fn collect_jump_hops(
    index: &VaultIndex,
    jump_id: ItemId,
    visited: &mut BTreeSet<ItemId>,
    out: &mut Vec<JumpHop>,
) -> Result<(), String> {
    if !visited.insert(jump_id) {
        return Err("ProxyJump cycle detected in host configuration".to_owned());
    }
    let hop = index
        .complete_host(jump_id)
        .ok_or_else(|| format!("ProxyJump host {jump_id} not found"))?;
    for nested in &hop.jump_hosts {
        collect_jump_hops(index, *nested, visited, out)?;
    }
    let username = hop
        .username
        .clone()
        .or_else(|| {
            std::env::var("USER")
                .ok()
                .and_then(|u| Username::new(u).ok())
        })
        .ok_or_else(|| format!("jump host '{}' requires a username", hop.label))?;
    let auth = auth_of(index, &hop);
    out.push(JumpHop {
        host: addresses::address_of(jump_id, &hop),
        port: hop.port,
        username,
        auth,
    });
    Ok(())
}

fn default_db_path(chosen: &vaults::Chosen) -> PathBuf {
    if let Some(path) = chosen.database() {
        return path;
    }
    // No home and no data dir at all is a broken environment; a relative path
    // keeps the old behaviour and surfaces as a clear open error in the UI.
    core_platform::vault_path().unwrap_or_else(|| PathBuf::from("vault.db"))
}

pub(crate) fn user_home() -> Option<PathBuf> {
    core_platform::home()
}

/// WebKitGTK zooms the page on a touchpad pinch and has no setting to stop it.
/// Claim the gesture on the window, before the web view sees it.
#[cfg(target_os = "linux")]
fn block_pinch_zoom(window: &tauri::WebviewWindow) {
    use gtk::prelude::*;

    let Ok(window) = window.gtk_window() else {
        return;
    };
    let pinch = gtk::GestureZoom::new(&window);
    pinch.set_propagation_phase(gtk::PropagationPhase::Capture);
    pinch.connect_begin(|gesture, _| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
    });
    // GTK only borrows the controller, so it has to live as long as the window.
    window.connect_destroy(move |_| pinch.reset());
}

/// The one window, as `tauri.conf.json` describes it, and unable to go or open anything else.
fn open_window(
    app: &tauri::AppHandle,
    chosen: &vaults::Chosen,
) -> tauri::Result<tauri::WebviewWindow> {
    let config = app
        .config()
        .app
        .windows
        .first()
        .ok_or(tauri::Error::WindowNotFound)?;
    let mut window = tauri::WebviewWindowBuilder::from_config(app, config)?;
    if let Some(title) = chosen.title() {
        window = window.title(title);
    }
    if let Some(folder) = chosen.page_storage() {
        window = window.data_directory(folder);
    }
    #[cfg(target_os = "macos")]
    if let Some(number) = chosen.number() {
        window = window.profile_identifier(number);
    }
    window
        .on_navigation(guard::stays_in_app)
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .build()
}

/// What is left of the last crash. It holds nothing of the vault, so it may be read while locked.
#[tauri::command]
fn crash_note() -> Option<String> {
    core_platform::crash_note("desktop")
}

#[tauri::command]
fn crash_note_forget() -> Result<(), String> {
    core_platform::forget_crash_note("desktop").map_err(|e| e.to_string())
}

/// `tauri.conf.json`, the page and what it may do. Once only: the macro can't be used twice.
fn context<R: tauri::Runtime>() -> tauri::Context<R> {
    tauri::generate_context!()
}

/// Start the Tauri desktop application.
pub fn run() {
    core_platform::keep_crash_notes("desktop", env!("CARGO_PKG_VERSION"), || {});
    #[cfg(target_os = "linux")]
    graphics::choose_drawing();
    if let Err(e) = core_platform::no_memory_in_core_dumps() {
        tracing::warn!(error = %e, "core dumps stay as they are");
    }
    runtime::start();
    let chosen = match vaults::Chosen::from_args(std::env::args_os()) {
        Ok(chosen) => chosen,
        // Not the usual vault instead: the user asked for another one.
        Err(e) => {
            eprintln!("acorn: {e}");
            // Started from a shortcut, nobody reads that.
            file_window::say(&e);
            std::process::exit(2);
        }
    };
    let _ = core_platform::protect_data_dir()
        .inspect_err(|e| tracing::warn!(error = %e, "other users may see Acorn's folder"));
    let database = default_db_path(&chosen);
    // Kept until Acorn ends. Without it, only the list of vaults says less.
    let _open = core_platform::mark_open(&database)
        .inspect_err(|e| tracing::warn!(error = %e, "can't mark the vault as open"));
    let running = core_platform::mark_running()
        .inspect_err(|e| tracing::warn!(error = %e, "can't say that Acorn runs"))
        .ok();
    let state = AppState::new(database);
    let mut app = tauri::Builder::default();
    if let Some(plugin) = update::plugin() {
        app = app.plugin(plugin);
    }
    let app = app
        .manage(state)
        .manage(chosen)
        .manage(vaults::Running(running))
        .manage(update::Updates::default())
        .setup(|app| {
            // The page storage of the usual vault, with names and addresses of servers.
            if let Ok(folder) = app.path().app_local_data_dir() {
                let _ = core_platform::make_private_dir(&folder).inspect_err(
                    |e| tracing::warn!(error = %e, "other users may see the page storage"),
                );
            }
            let window = open_window(app.handle(), &app.state::<vaults::Chosen>())?;
            #[cfg(target_os = "linux")]
            block_pinch_zoom(&window);
            #[cfg(target_os = "linux")]
            screen_lock::watch(app.handle());
            let _ = window;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            file_window::path_choose,
            fonts::fonts_list,
            graphics::graphics_chip,
            vault_status,
            vault_create,
            vault_unlock,
            vault_unlock_recovery,
            vault_change_password,
            vault_renew_recovery_key,
            vault_lock,
            vault_touch,
            vault_auto_lock,
            window_attention,
            hosts_list,
            hosts_save,
            hosts_delete,
            addresses::hosts_use_addresses,
            place::hosts_place,
            place::hosts_neighbours,
            groups::groups_list,
            groups::groups_save,
            groups::groups_delete,
            credentials_list,
            credentials_create,
            credentials_update,
            credentials_delete,
            keys::keys_generate,
            keys::keys_public,
            keys::keys_install,
            to_key::hosts_to_key,
            looks::looks_fetch,
            link_open,
            clipboard_text,
            message::message_read,
            message::message_take,
            message::message_copied,
            crash_note,
            crash_note_forget,
            message::message_forget,
            clipboard_picture,
            known_hosts_list,
            known_hosts_trust,
            sync::sync_computers,
            announced::known_hosts_take_announced,
            known_hosts_remove,
            import::import_openssh_defaults,
            import::import_key_files,
            import::other_app_files,
            import::other_app_read,
            import::other_app_import,
            network::network_devices,
            network::network_import,
            ssh_connect_host,
            ssh_quick_connect,
            auth_prompt::ssh_auth_respond,
            ssh_write,
            ssh_ack,
            ssh_resize,
            ssh_disconnect,
            m2_m5::snippets_list,
            m2_m5::snippets_save,
            m2_m5::snippets_delete,
            m2_m5::snippets_render,
            m2_m5::tunnels_list,
            m2_m5::tunnels_save,
            m2_m5::tunnels_delete,
            m2_m5::tunnel_start,
            m2_m5::tunnel_stop,
            m2_m5::tunnels_active,
            m2_m5::sftp_list_dir,
            m2_m5::sftp_mkdir,
            m2_m5::sftp_rename,
            m2_m5::sftp_delete,
            files::files_put,
            files::local_list_dir,
            files::sftp_transfer,
            files::sftp_copy_between,
            files::sftp_cancel,
            m2_m5::sftp_transfers,
            m2_m5::themes_list,
            m2_m5::themes_import,
            m2_m5::themes_auto_fix_contrast,
            m2_m5::terminals_detect,
            m2_m5::terminal_launch_external,
            extensions::extension_read,
            extensions::extension_command,
            extensions::extension_run,
            remote::session_run,
            remote::host_detect_os,
            remote::remote_edit,
            remote::edits_unsent,
            remote::edits_discard,
            recording::recording_start,
            recording::recording_append,
            recording::recording_stop,
            m2_m5::ssh_config_export,
            m2_m5::vault_health_audit,
            m2_m5::agent_status,
            agent_choice::agent_use,
            agent_choice::agents_found,
            m2_m5::agent_start,
            m2_m5::agent_stop,
            sync::sync_folder_now,
            sync::sync_folder_vaults,
            sync::sync_join,
            sync::vault_use_old,
            vaults::vaults_list,
            vaults::vault_window,
            sync_server::sync_server_now,
            sync_server::sync_server_vaults,
            sync_server::sync_server_join,
            update::update_way,
            update::update_look,
            update::update_download,
            update::update_stop,
            update::update_closes,
            update::update_install,
            m2_m5::vault_backup_export,
            m2_m5::vault_backup_import,
        ])
        .build(context());
    match app {
        Ok(app) => app.run(|_, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                remote::delete_copies();
            }
        }),
        Err(err) => tracing::error!("desktop app failed: {err}"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use core_vault::{replace_password, unlock_with_password};
    use tokio::io::AsyncReadExt as _;

    use super::import::tests::open_state;
    use super::*;

    fn temp_home() -> PathBuf {
        let home = std::env::temp_dir().join(format!("acorn-lib-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    fn secret(text: &str) -> SecretString {
        SecretString::from(text)
    }

    /// The key takes a moment to compute, and the screen can lock meanwhile.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_lock_during_unlocking_wins() {
        let home = temp_home();
        let state = open_state(&home);
        lock_now(&state).await.unwrap();
        let password = secret("test-master-password");
        let runtime = tokio::runtime::Handle::current();
        let unlocked = tokio::task::block_in_place(|| {
            unlock(&state, |header| {
                let vault = unlock_with_password(header, &password);
                runtime.block_on(lock_now(&state)).unwrap();
                vault
            })
        });
        assert!(state.active.lock().unwrap().is_none(), "it is open");
        assert!(unlocked.is_err());
        unlock(&state, |header| unlock_with_password(header, &password)).unwrap();
        assert!(state.active.lock().unwrap().is_some());
        drop(state); // Windows deletes no file that is open.
        std::fs::remove_dir_all(home).unwrap();
    }

    /// The credentials were read while the vault was open; that must not be enough.
    #[tokio::test]
    async fn locking_ends_a_connection_that_is_being_made() {
        let home = temp_home();
        let state = Arc::new(open_state(&home));
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = ConnectTarget {
            host: Hostname::new("127.0.0.1").unwrap(),
            port: Port::new(server.local_addr().unwrap().port()).unwrap(),
            username: Username::new("x").unwrap(),
            auth: vec![],
            jump_chain: vec![],
        };
        let terminal = TerminalOptions {
            tmux: None,
            startup: None,
            mosh: false,
            ssh: agent_choice::ssh_config(),
        };
        let connecting = tokio::spawn({
            let state = Arc::clone(&state);
            let locked = state.locks.subscribe();
            async move {
                let page = Channel::new(|_| Ok(()));
                let trust = TrustSnapshot::from_vault(vec![]);
                run_connect(
                    &state,
                    locked,
                    None,
                    terminal,
                    target,
                    trust,
                    (80, 24),
                    page,
                )
                .await
            }
        });
        // Connected, and the server says nothing.
        let (mut tcp, _) = server.accept().await.unwrap();
        lock_now(&state).await.unwrap();

        let soon = Duration::from_secs(3);
        let result = tokio::time::timeout(soon, connecting)
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(result, ConnectResultDto::Error { message, .. } if message.contains("locked"))
        );
        let mut sent = Vec::new();
        let ended = tokio::time::timeout(soon, tcp.read_to_end(&mut sent)).await;
        assert!(ended.is_ok(), "the connection is still open");
        assert!(state.sessions.lock().await.is_empty());
        drop(state);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_credential_is_renamed_replaced_and_deleted() {
        let home = temp_home();
        let state = import::tests::open_state(&home);
        let secret = |s: &str| CredentialSecret::Password {
            password: SecretString::from(s),
        };
        let id = {
            let mut guard = state.active.lock().unwrap();
            let active = guard.as_mut().unwrap();
            let meta = ItemMeta::new(active.info.id, ItemKind::Credential);
            let payload = ItemPayload::Credential(Credential {
                label: Label::new("old").unwrap(),
                username: None,
                secret: secret("first"),
                replaces: None,
                newer: core_domain::Newer::default(),
            });
            let store = state.open_store().unwrap();
            store.put_item(&active.unlocked, &meta, &payload).unwrap();
            active.index.insert(meta, payload);
            meta.id
        };
        // What the vault on the disk says, not only what is in memory.
        let stored = || {
            let guard = state.active.lock().unwrap();
            let store = state.open_store().unwrap();
            match store
                .get_item(&guard.as_ref().unwrap().unlocked, id)
                .unwrap()
            {
                Some((_, ItemPayload::Credential(c))) => match c.secret {
                    CredentialSecret::Password { password } => {
                        Some((c.label.to_string(), password.expose_secret().to_owned()))
                    }
                    _ => None,
                },
                _ => None,
            }
        };
        let name = id.to_string();
        let ring = AgentKeyRing::new();
        let key = |state: &AppState, s: CredentialSecret, rev| {
            update_credential(state, (&name, rev), "new".into(), None, Some(s))
        };
        update_credential(&state, (&name, 1), "new".into(), Some("ops".into()), None).unwrap();
        assert_eq!(stored(), Some(("new".into(), "first".into())));
        assert!(
            key(&state, secret("late"), 1).is_err(),
            "the form was opened before the last change"
        );
        key(&state, secret("second"), 2).unwrap();
        assert_eq!(stored(), Some(("new".into(), "second".into())));
        assert!(update_credential(&state, (&name, 3), " ".into(), None, None).is_err());

        // The agent follows, or it would sign with a key that is gone.
        if let Some(active) = state.active.lock().unwrap().as_mut() {
            active.serve_keys(ring.clone());
        }
        assert_eq!(ring.len(), 0);
        let made = core_ssh::generate_ed25519("k").unwrap().private_key;
        let made = CredentialSecret::PrivateKey {
            private_key: made,
            passphrase: None,
            certificate: None,
        };
        key(&state, made, 3).unwrap();
        assert_eq!(ring.len(), 1);

        delete_credential(&state, &name).unwrap();
        assert_eq!(stored(), None);
        assert_eq!(ring.len(), 0);
        assert!(delete_credential(&state, &name).is_err());
        assert!(update_credential(&state, (&name, 5), "x".into(), None, None).is_err());
        drop(state);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_key_that_could_never_sign_in_is_not_saved() {
        let save = |private_key: &str, passphrase: Option<&str>| {
            credential_from(NewCredentialInputDto::PrivateKey {
                label: "k".into(),
                username: None,
                private_key: private_key.into(),
                passphrase: passphrase.map(Into::into),
                certificate: None,
            })
            .err()
        };
        let good = core_ssh::generate_ed25519("k").unwrap().private_key;
        let good = good.expose_secret();
        assert_eq!(save(good, None), None);
        let half = &good[..good.len() / 2];
        assert!(save(half, None).unwrap().contains("whole file"));
        assert!(save("ssh-ed25519 AAAA", None).is_some(), "a public key");
    }

    #[test]
    fn a_second_vault_is_not_made() {
        let home = temp_home();
        let state = open_state(&home);
        let again = create_first_vault(&state, "b".to_owned(), &secret("long enough"));
        assert!(again.unwrap_err().contains("already has a vault"));
        assert_eq!(state.open_store().unwrap().list_vaults().unwrap().len(), 1);
        drop(state);
        std::fs::remove_dir_all(&home).unwrap();

        let empty = AppState::new(std::env::temp_dir().join(format!("{}.db", Uuid::now_v7())));
        let short = create_first_vault(&empty, "a".to_owned(), &secret("seven77"));
        assert!(short.unwrap_err().contains("at least 8"));
    }

    #[test]
    fn a_new_password_is_stored_only_when_the_old_one_was_right() {
        let home = temp_home();
        let state = open_state(&home);
        let id = state.active.lock().unwrap().as_ref().unwrap().info.id;
        let stored = || state.open_store().unwrap().get_vault(id).unwrap().1;
        let before = stored();
        let change = |current: &str| {
            change_header(&state, |h| {
                replace_password(h, &secret(current), &secret("the new one")).map(|h| (h, ()))
            })
        };
        assert_eq!(
            change("a wrong guess").unwrap_err(),
            "wrong master password"
        );
        assert_eq!(stored(), before);

        change("test-master-password").unwrap();
        assert!(unlock_with_password(&stored(), &secret("the new one")).is_ok());
        assert!(unlock_with_password(&stored(), &secret("test-master-password")).is_err());

        *state.active.lock().unwrap() = None;
        assert_eq!(change("the new one").unwrap_err(), "vault is locked");
        drop(state);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_tmux_name_can_never_carry_a_command() {
        for bad in ["", "a b", "a;reboot", "$(id)", "-t", "a\rb", "a.b"] {
            assert!(tmux_session_name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(tmux_session_name("acorn_1-x").as_deref(), Ok("acorn_1-x"));
    }
}
