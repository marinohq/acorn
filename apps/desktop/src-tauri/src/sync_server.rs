//! Sync through a folder on the user's own server, over SFTP.
//!
//! Nobody may be at the computer when this runs, so it never asks for anything: the server's key
//! has to be trusted already, and the vault has to hold what signs in. The connection is kept
//! between two syncs and ends when the vault is locked.

use std::time::Duration;

use core_domain::{ItemId, QuickConnect, Timestamp, Username, VaultId};
use core_sftp::SftpClient;
use core_ssh::{
    AuthMethod, ConnectError, ConnectTarget, HostKeyDecision, Session, SshConfig, TrustSnapshot,
    connect,
};
use core_sync::{SyncError, join_contents};
use core_sync_ssh::{RemoteError, RemoteFolder};
use secrecy::SecretString;
use serde::Serialize;
use tauri::State;

use crate::sync::{FolderVaultDto, SyncResultDto, not_open, open_vault_id, settle};
use crate::{
    AppState, CLOSE_PATIENCE, VaultStatusDto, current_status, load_user_known_hosts, open_vault,
    way_to,
};

/// Long enough for a first sync over a slow line, short enough that a dead one is given up.
const PATIENCE: Duration = Duration::from_secs(180);

/// A connection that is kept for the next sync.
pub(crate) struct SyncLink {
    host: ItemId,
    typed: String,
    session: Session,
    sftp: SftpClient,
    folder: RemoteFolder,
}

impl SyncLink {
    pub(crate) async fn close(self) {
        let _ = tokio::time::timeout(CLOSE_PATIENCE, self.session.close()).await;
    }
}

/// End the connection, if no sync is using it. One that does sees the lock itself.
pub(crate) fn drop_link(state: &AppState) {
    if let Ok(mut slot) = state.sync_link.try_lock()
        && let Some(link) = slot.take()
    {
        tokio::spawn(link.close());
    }
}

/// Sync with `folder` on one of the user's servers.
#[tauri::command]
pub(crate) async fn sync_server_now(
    state: State<'_, AppState>,
    host_id: String,
    folder: String,
    accept_older: bool,
) -> Result<SyncResultDto, String> {
    let host: ItemId = host_id.parse().map_err(|_| "unknown server".to_owned())?;
    let mut slot = state
        .sync_link
        .try_lock()
        .map_err(|_| "a sync is still running".to_owned())?;
    let mut locked = state.locks.subscribe();
    let vault = open_vault_id(&state)?;
    let kept = slot
        .take()
        .filter(|link| link.host == host && link.typed == folder);
    let work = async {
        // One that was kept may have died meanwhile: with the laptop asleep, or the server.
        if let Some(mut link) = kept
            && let Ok(contents) = link.folder.read(&link.sftp, vault).await
        {
            return Ok(finish(&state, link, vault, contents, accept_older).await?);
        }
        let mut link = open(&state, host, &folder).await?;
        let contents = link
            .folder
            .read(&link.sftp, vault)
            .await
            .map_err(|e| e.to_string())?;
        Ok(finish(&state, link, vault, contents, accept_older).await?)
    };
    let (link, result) = tokio::select! {
        biased;
        _ = locked.changed() => return Err(not_open()),
        done = tokio::time::timeout(PATIENCE, work) => match done {
            Err(_) => return Err("the server took too long".to_owned()),
            Ok(Err(Failed::ForNow(why))) => return Err(why),
            Ok(Err(Failed::NeedsUser(why))) => return Ok(SyncResultDto::refused(why)),
            Ok(Ok(done)) => done,
        }
    };
    // Asked again while the slot is held: a lock from now on finds the link in it.
    if locked.has_changed().unwrap_or(true) {
        tokio::spawn(link.close());
    } else {
        *slot = Some(link);
    }
    result
}

/// Why a sync didn't happen.
enum Failed {
    /// Another try later may work.
    ForNow(String),
    /// It stays like that until the user does something. Repeating a refused sign-in can get the
    /// address blocked by the server.
    NeedsUser(String),
}

impl From<String> for Failed {
    fn from(why: String) -> Self {
        Self::ForNow(why)
    }
}

type Done = (SyncLink, Result<SyncResultDto, String>);

async fn finish(
    state: &AppState,
    mut link: SyncLink,
    vault: VaultId,
    contents: core_sync::FolderContents,
    accept_older: bool,
) -> Result<Done, String> {
    let (outgoing, reloaded) = match settle(state, vault, contents, accept_older) {
        Ok(settled) => settled,
        Err(e) => {
            let asked = SyncResultDto::question(e).map_err(|e| e.to_string())?;
            return Ok((link, Ok(asked)));
        }
    };
    let written = match reloaded {
        Ok(()) => link
            .folder
            .write(&link.sftp, &outgoing, vault)
            .await
            .map_err(as_sync_error),
        Err(e) => Err(e),
    };
    let store = state.open_store()?;
    let report = outgoing.finish(&store, written);
    let result = report
        .map(SyncResultDto::from_report)
        .map_err(|e| e.to_string());
    Ok((link, result))
}

fn as_sync_error(e: RemoteError) -> SyncError {
    match e {
        RemoteError::Sync(e) => e,
        e => std::io::Error::other(e.to_string()).into(),
    }
}

async fn open(state: &AppState, host: ItemId, typed: &str) -> Result<SyncLink, Failed> {
    let folder = RemoteFolder::new(typed).map_err(|e| e.to_string())?;
    let (target, trust, config) = {
        let guard = state
            .active
            .lock()
            .map_err(|_| "state lock poisoned".to_owned())?;
        let active = guard.as_ref().ok_or_else(not_open)?;
        let (_, target, trust, config) = way_to(active, host)?;
        (target, trust, config)
    };
    let session = connect(&target, &trust, &config).await.map_err(|e| {
        if e.needs_user() {
            Failed::NeedsUser(refusal(&e))
        } else {
            Failed::ForNow(refusal(&e))
        }
    })?;
    let sftp = SftpClient::open(&session)
        .await
        .map_err(|e| e.to_string())?;
    Ok(SyncLink {
        host,
        typed: typed.to_owned(),
        session,
        sftp,
        folder,
    })
}

fn refusal(e: &ConnectError) -> String {
    match e {
        ConnectError::HostKeyRejected(r) => match r.decision {
            HostKeyDecision::Unknown { .. } => format!(
                "{} isn't known yet. Connect to it once and check its key",
                r.host
            ),
            _ => format!(
                "the key of {} isn't the one Acorn knows. Nothing was sent. Connect to it to see more",
                r.host
            ),
        },
        e => e.to_string(),
    }
}

/// What a server said to a computer that has no vault yet.
#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum ServerLookDto {
    /// The user has to compare this with what the server's owner says.
    UnknownKey {
        host: String,
        algorithm: String,
        fingerprint: String,
    },
    Vaults {
        vaults: Vec<FolderVaultDto>,
    },
}

/// Which vaults are on a server. `trusted` is the fingerprint the user has said yes to.
#[tauri::command]
pub(crate) async fn sync_server_vaults(
    state: State<'_, AppState>,
    address: String,
    password: Option<String>,
    folder: String,
    trusted: Option<String>,
) -> Result<ServerLookDto, String> {
    without_vault(&state)?;
    let place = RemoteFolder::new(&folder).map_err(|e| e.to_string())?;
    let session = match sign_in(&address, password, trusted.as_deref()).await? {
        SignedIn::Yes(session) => session,
        SignedIn::Unknown(look) => return Ok(look),
    };
    let found = async {
        let sftp = SftpClient::open(&session).await?;
        place.vaults(&sftp).await
    }
    .await;
    session.close().await;
    let vaults = found.map_err(|e: RemoteError| e.to_string())?;
    Ok(ServerLookDto::Vaults {
        vaults: vaults.iter().map(FolderVaultDto::from).collect(),
    })
}

/// Open one of them here. Only on a computer without a vault.
#[tauri::command]
pub(crate) async fn sync_server_join(
    state: State<'_, AppState>,
    address: String,
    password: Option<String>,
    folder: String,
    trusted: Option<String>,
    vault_id: String,
    master_password: String,
) -> Result<VaultStatusDto, String> {
    let locks = state.lock_count();
    let master = SecretString::from(master_password);
    let id: VaultId = vault_id.parse().map_err(|_| "unknown vault".to_owned())?;
    without_vault(&state)?;
    let mut place = RemoteFolder::new(&folder).map_err(|e| e.to_string())?;
    let session = match sign_in(&address, password, trusted.as_deref()).await? {
        SignedIn::Yes(session) => session,
        SignedIn::Unknown(_) => return Err("the server's key changed just now".to_owned()),
    };
    let sftp = SftpClient::open(&session)
        .await
        .map_err(|e| e.to_string())?;
    let contents = place.read(&sftp, id).await.map_err(|e| e.to_string())?;
    let (info, unlocked, outgoing) = {
        let store = state.open_store()?;
        join_contents(&store, contents, id, &master).map_err(|e| e.to_string())?
    };
    // From here on the vault is here, whatever the server says.
    let written = place.write(&sftp, &outgoing, id).await;
    session.close().await;
    let (report, items) = {
        let store = state.open_store()?;
        let report = outgoing.finish_join(&store, written.map_err(as_sync_error));
        let items = store.list_items(&unlocked).map_err(|e| e.to_string())?;
        (report, items)
    };
    open_vault(&state, locks, info, unlocked, items)?;
    Ok(current_status(&state)?.not_written(report.not_written))
}

fn without_vault(state: &AppState) -> Result<(), String> {
    let store = state.open_store()?;
    if store.list_vaults().map_err(|e| e.to_string())?.is_empty() {
        Ok(())
    } else {
        Err("this computer already has a vault".to_owned())
    }
}

enum SignedIn {
    Yes(Session),
    Unknown(ServerLookDto),
}

async fn sign_in(
    address: &str,
    password: Option<String>,
    trusted: Option<&str>,
) -> Result<SignedIn, String> {
    let parsed = QuickConnect::parse(address).map_err(|e| e.to_string())?;
    let username = parsed
        .username
        .or_else(|| {
            std::env::var("USER")
                .ok()
                .and_then(|u| Username::new(u).ok())
        })
        .ok_or_else(|| "enter the server as user@address".to_owned())?;
    let mut auth = vec![AuthMethod::agent()];
    if let Some(password) = password.filter(|p| !p.is_empty()) {
        // First, so that a full agent doesn't use up the server's tries.
        auth.insert(0, AuthMethod::password(SecretString::from(password)));
    }
    let target = ConnectTarget {
        host: parsed.hostname,
        port: parsed.port,
        username,
        auth,
        jump_chain: Vec::new(),
    };
    let config = SshConfig::default();
    let trust = TrustSnapshot::new(Vec::new(), load_user_known_hosts());
    let rejected = match connect(&target, &trust, &config).await {
        Ok(session) => return Ok(SignedIn::Yes(session)),
        Err(ConnectError::HostKeyRejected(r)) => r,
        Err(e) => return Err(e.to_string()),
    };
    let HostKeyDecision::Unknown {
        fingerprint,
        algorithm,
    } = &rejected.decision
    else {
        return Err(refusal(&ConnectError::HostKeyRejected(rejected)));
    };
    if trusted != Some(fingerprint.as_str()) {
        return Ok(SignedIn::Unknown(ServerLookDto::UnknownKey {
            host: rejected.host.to_string(),
            algorithm: algorithm.clone(),
            fingerprint: fingerprint.clone(),
        }));
    }
    // Exactly the key the user said yes to. Another one now is refused like anywhere else.
    let known = rejected
        .into_trusted_known_host(Timestamp::now())
        .map_err(|e| e.to_string())?;
    let trust = TrustSnapshot::new(known.into_iter().collect(), load_user_known_hosts());
    connect(&target, &trust, &config)
        .await
        .map(SignedIn::Yes)
        .map_err(|e| refusal(&e))
}
