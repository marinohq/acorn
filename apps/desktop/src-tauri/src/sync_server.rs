//! Sync through a folder on the user's own server, over SFTP.
//!
//! Nobody may be at the computer when this runs, so it never asks for anything: the server's key
//! has to be trusted already, and the vault has to hold what signs in. The connection is kept
//! between two syncs and ends when the vault is locked.

use std::collections::BTreeSet;
use std::time::Duration;

use core_domain::{Hostname, ItemId, QuickConnect, Timestamp, Username, VaultId};
use core_sftp::SftpClient;
use core_ssh::{
    AuthMethod, ConnectError, ConnectTarget, HostKeyDecision, Session, TrustSnapshot, connect,
};
use core_store::{VaultIndex, VaultStore};
use core_sync::{Accept, SyncError, join_contents};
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
    /// What it was opened with. After a change there, the old connection leads to the wrong place.
    way: Way,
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
    accept_deletions: bool,
) -> Result<SyncResultDto, String> {
    let accept = Accept {
        older: accept_older,
        deletions: accept_deletions,
    };
    let host: ItemId = host_id.parse().map_err(|_| "unknown server".to_owned())?;
    let mut slot = state
        .sync_link
        .try_lock()
        .map_err(|_| "a sync is still running".to_owned())?;
    let mut locked = state.locks.subscribe();
    let vault = open_vault_id(&state)?;
    let way = {
        let mut guard = state
            .active
            .lock()
            .map_err(|_| "state lock poisoned".to_owned())?;
        let active = guard.as_mut().ok_or_else(not_open)?;
        // What `acorn-tui` changed counts too, such as a revoked key.
        crate::sync::reload_if_changed(&state, active)?;
        what_leads_to(&active.index, host)
    };
    let kept = match slot.take() {
        Some(link) if link.host == host && link.typed == folder && link.way == way => Some(link),
        Some(old) => {
            tokio::spawn(old.close());
            None
        }
        None => None,
    };
    let reach = async {
        // One that was kept may have died meanwhile: with the laptop asleep, or the server.
        if let Some(mut link) = kept
            && let Ok(contents) = link.folder.read(&link.sftp, vault).await
        {
            return Ok((link, contents));
        }
        let mut link = open(&state, host, &folder, way).await?;
        let contents = link
            .folder
            .read(&link.sftp, vault)
            .await
            .map_err(|e| e.to_string())?;
        Ok((link, contents))
    };
    let (mut link, contents) = tokio::select! {
        biased;
        _ = locked.changed() => return Err(not_open()),
        done = tokio::time::timeout(PATIENCE, reach) => match done {
            Err(_) => return Err(TOO_LONG.to_owned()),
            Ok(Err(Failed::ForNow(why))) => return Err(why),
            Ok(Err(Failed::NeedsUser(why))) => return Ok(SyncResultDto::refused(why)),
            Ok(Ok(done)) => done,
        }
    };
    let (result, usable) = finish(&state, &mut link, vault, contents, accept, &mut locked).await;
    if usable {
        *slot = Some(link);
    } else {
        tokio::spawn(link.close());
    }
    drop(slot);
    // Asked again now that the link is where a lock looks for it. A lock just before found nothing.
    if locked.has_changed().unwrap_or(true) {
        drop_link(&state);
    }
    result
}

const TOO_LONG: &str = "the server took too long";

/// Items with their revision, and the address in use of each host.
type Way = (Vec<(ItemId, u64)>, Vec<Hostname>);

/// Everything that says how to reach and trust `host`.
fn what_leads_to(index: &VaultIndex, host: ItemId) -> Way {
    let mut addresses = Vec::new();
    let mut way: BTreeSet<_> = index
        .known_hosts()
        .map(|(m, _)| (m.id, m.revision))
        .collect();
    let mut seen = BTreeSet::new();
    let mut next = vec![host];
    while let Some(id) = next.pop() {
        if !seen.insert(id) {
            continue;
        }
        if let Some((m, h)) = index.host(id) {
            way.insert((id, m.revision));
            addresses.push(crate::addresses::address_of(id, h));
            next.extend(h.group);
            next.extend(h.credential);
            next.extend(&h.jump_hosts);
        } else if let Some((m, g)) = index.group(id) {
            way.insert((id, m.revision));
            next.extend(g.parent);
            next.extend(g.credential);
            next.extend(&g.jump_hosts);
        } else if let Some((m, _)) = index.credential(id) {
            way.insert((id, m.revision));
        }
    }
    (way.into_iter().collect(), addresses)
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

/// Settle and write. The second result says whether the connection can be used again.
///
/// What was received is in the vault before anything is written. So neither a server that stops
/// answering nor a lock may end this early: the user has to hear of a changed master password.
async fn finish(
    state: &AppState,
    link: &mut SyncLink,
    vault: VaultId,
    contents: core_sync::FolderContents,
    accept: Accept,
    locked: &mut tokio::sync::watch::Receiver<u64>,
) -> (Result<SyncResultDto, String>, bool) {
    let (outgoing, reloaded) = match settle(state, vault, contents, accept) {
        Ok(settled) => settled,
        Err(e) => return (SyncResultDto::question(e).map_err(|e| e.to_string()), true),
    };
    let gave_up = |why: String| (Err(std::io::Error::other(why).into()), false);
    let (written, usable) = match reloaded {
        Ok(()) => tokio::select! {
            biased;
            _ = locked.changed() => gave_up(not_open()),
            done = write_within(link, &outgoing, vault) => match done {
                None => gave_up(TOO_LONG.to_owned()),
                Some(done) => (done, true),
            }
        },
        Err(e) => (Err(e), true),
    };
    let result = state.open_store().and_then(|store| {
        outgoing
            .finish(&store, written)
            .map(|report| {
                // A lock meanwhile has cleared them.
                if !locked.has_changed().unwrap_or(true) {
                    state.computers.keep(&report);
                }
                SyncResultDto::from_report(report)
            })
            .map_err(|e| e.to_string())
    });
    (result, usable)
}

/// `None` if the server took too long.
async fn write_within(
    link: &mut SyncLink,
    outgoing: &core_sync::Outgoing,
    vault: VaultId,
) -> Option<Result<(), SyncError>> {
    let write = link.folder.write(&link.sftp, outgoing, vault);
    let done = tokio::time::timeout(PATIENCE, write).await.ok()?;
    Some(done.map_err(as_sync_error))
}

fn as_sync_error(e: RemoteError) -> SyncError {
    match e {
        RemoteError::Sync(e) => e,
        e => std::io::Error::other(e.to_string()).into(),
    }
}

async fn open(state: &AppState, host: ItemId, typed: &str, way: Way) -> Result<SyncLink, Failed> {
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
        way,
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
    let found = tokio::time::timeout(PATIENCE, async {
        let sftp = SftpClient::open(&session).await?;
        place.vaults(&sftp).await
    })
    .await;
    hang_up(session);
    let vaults = found
        .map_err(|_| TOO_LONG.to_owned())?
        .map_err(|e: RemoteError| e.to_string())?;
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
    let (sftp, contents) = tokio::time::timeout(PATIENCE, async {
        let sftp = SftpClient::open(&session).await?;
        let contents = place.read(&sftp, id).await?;
        Ok::<_, RemoteError>((sftp, contents))
    })
    .await
    .map_err(|_| TOO_LONG.to_owned())?
    .map_err(|e| e.to_string())?;
    let (info, unlocked, outgoing) = {
        let store = state.open_store()?;
        // Again: another one may have been made while the server was read.
        no_vault_in(&store)?;
        join_contents(&store, contents, id, &master).map_err(|e| e.to_string())?
    };
    // From here on the vault is here, whatever the server says.
    let written = tokio::time::timeout(PATIENCE, place.write(&sftp, &outgoing, id))
        .await
        .map_or_else(
            |_| Err(std::io::Error::other(TOO_LONG).into()),
            |done| done.map_err(as_sync_error),
        );
    hang_up(session);
    let (report, items) = {
        let store = state.open_store()?;
        let report = outgoing.finish_join(&store, written);
        let items = store.list_items(&unlocked).map_err(|e| e.to_string())?;
        (report, items)
    };
    open_vault(&state, locks, info, unlocked, items)?;
    Ok(current_status(&state)?.not_written(report.not_written))
}

/// Say goodbye without making anyone wait for it.
fn hang_up(session: Session) {
    tokio::spawn(async move {
        let _ = tokio::time::timeout(CLOSE_PATIENCE, session.close()).await;
    });
}

fn without_vault(state: &AppState) -> Result<(), String> {
    no_vault_in(&*state.open_store()?)
}

fn no_vault_in(store: &VaultStore) -> Result<(), String> {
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
    let config = crate::agent_choice::ssh_config();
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use core_domain::{
        Credential, CredentialSecret, Group, Host, Hostname, ItemKind, ItemMeta, ItemPayload, Label,
    };

    use super::*;

    /// A kept connection would go on to a machine, or with a key, that the user has given up.
    #[test]
    fn a_connection_is_only_kept_while_nothing_on_its_way_changed() {
        let vault = VaultId::new();
        let mut index = VaultIndex::default();
        let put = |index: &mut VaultIndex, kind, payload| {
            let meta = ItemMeta::new(vault, kind);
            index.insert(meta, payload);
            meta
        };
        let name = |n: &str| Label::new(n).unwrap();
        let host = |n: &str| Host::new(name(n), Hostname::new(n).unwrap());
        let key = put(
            &mut index,
            ItemKind::Credential,
            ItemPayload::Credential(Credential {
                label: name("k"),
                username: None,
                secret: CredentialSecret::Agent,
                replaces: None,
                newer: core_domain::Newer::default(),
            }),
        );
        let gate = put(&mut index, ItemKind::Host, ItemPayload::Host(host("gate")));
        let mut group = Group::new(name("home"));
        group.credential = Some(key.id);
        group.jump_hosts = vec![gate.id];
        let group = put(&mut index, ItemKind::Group, ItemPayload::Group(group));
        let mut nas = host("nas");
        nas.group = Some(group.id);
        let nas = put(&mut index, ItemKind::Host, ItemPayload::Host(nas));
        let other = put(&mut index, ItemKind::Host, ItemPayload::Host(host("other")));

        let before = what_leads_to(&index, nas.id);
        let changed = |index: &mut VaultIndex, meta: ItemMeta| {
            let payload = match meta.kind {
                ItemKind::Host => ItemPayload::Host(index.host(meta.id).unwrap().1.clone()),
                ItemKind::Group => ItemPayload::Group(index.group(meta.id).unwrap().1.clone()),
                _ => ItemPayload::Credential(index.credential(meta.id).unwrap().1.clone()),
            };
            index.insert(meta.bumped(), payload);
        };
        changed(&mut index, other);
        assert_eq!(what_leads_to(&index, nas.id), before);
        for meta in [nas, group, gate, key] {
            let before = what_leads_to(&index, nas.id);
            changed(&mut index, meta);
            assert_ne!(what_leads_to(&index, nas.id), before, "{:?}", meta.kind);
        }
        let before = what_leads_to(&index, nas.id);
        index.remove(key.id);
        assert_ne!(what_leads_to(&index, nas.id), before);
    }
}
