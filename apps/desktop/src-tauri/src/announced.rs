//! Host keys that a server announced and proved, until the user says yes or no.

use std::sync::{Arc, Mutex};

use core_domain::{Host, ItemId, ItemKind, ItemMeta, ItemPayload, KnownHost};
use core_ssh::known_hosts::fingerprint_sha256_base64;
use core_ssh::{Announcement, ConnectTarget, ProvenUpdate, Session, TrustSnapshot};
use serde::Serialize;
use tauri::State;
use tokio::sync::watch;
use uuid::Uuid;

use crate::stream::EventSink;
use crate::{ActiveVault, AppState, TerminalEventDto, load_user_known_hosts, sync};

/// The page gets the id and what to show. Only what is kept here can be saved.
#[derive(Clone, Default)]
pub(crate) struct AnnouncedKeys(Arc<Mutex<Vec<(String, ProvenUpdate)>>>);

impl AnnouncedKeys {
    /// Questions nobody answers don't pile up.
    const MAX: usize = 32;

    /// `None` if the vault was locked meanwhile. Locking first counts itself and then clears this.
    fn offer(&self, update: ProvenUpdate, locked: &watch::Receiver<u64>) -> Option<String> {
        let mut all = self.0.lock().ok()?;
        if locked.has_changed().unwrap_or(true) {
            return None;
        }
        all.retain(|(_, u)| (u.host(), u.port()) != (update.host(), update.port()));
        if all.len() >= Self::MAX {
            all.remove(0);
        }
        let id = Uuid::now_v7().to_string();
        all.push((id.clone(), update));
        Some(id)
    }

    /// Each can be taken once.
    fn take(&self, id: &str) -> Option<ProvenUpdate> {
        let mut all = self.0.lock().ok()?;
        let at = all.iter().position(|(i, _)| i == id)?;
        Some(all.remove(at).1)
    }

    pub(crate) fn clear(&self) {
        if let Ok(mut all) = self.0.lock() {
            all.clear();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShownKey {
    algorithm: String,
    fingerprint: String,
}

fn shown(keys: &[KnownHost]) -> Vec<ShownKey> {
    keys.iter()
        .map(|k| ShownKey {
            algorithm: k.algorithm.clone(),
            fingerprint: fingerprint_sha256_base64(&k.public_key).unwrap_or_default(),
        })
        .collect()
}

/// Listen for the keys of a server that was just connected, and tell the page if there is
/// something to decide.
pub(crate) fn listen(
    kept: AnnouncedKeys,
    session: Arc<Session>,
    target: &ConnectTarget,
    trust: TrustSnapshot,
    mut locked: watch::Receiver<u64>,
    sink: EventSink,
) {
    let (host, port) = (target.host.clone(), target.port);
    tokio::spawn(async move {
        let said = tokio::select! {
            biased;
            _ = locked.changed() => None,
            said = session.announced_keys(&host, port, &trust) => said,
        };
        drop(session);
        let event = match said {
            Some(Announcement::HasRevoked { fingerprint }) => TerminalEventDto::HostKeyRevoked {
                hostname: host.to_string(),
                fingerprint,
            },
            Some(Announcement::Update(update)) if update.worth_asking(&trust) => {
                let (new, gone) = (shown(update.new_keys()), shown(update.gone_keys()));
                let Some(id) = kept.offer(*update, &locked) else {
                    return;
                };
                TerminalEventDto::HostKeysAnnounced {
                    id,
                    hostname: host.to_string(),
                    new,
                    gone,
                }
            }
            _ => return,
        };
        sink.event(&event);
    });
}

/// The user said yes: save the new keys. If there are none, forget those that are gone.
///
/// Never both at once: first the new key has to be known, and the next connection asks about the
/// old one.
#[tauri::command]
pub(crate) fn known_hosts_take_announced(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let update = state
        .announced_keys
        .take(&id)
        .ok_or_else(|| "connect to the server again, then answer".to_owned())?;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    sync::reload_if_changed(&state, active)?;
    let (new, gone) = changes(active, &update)?;
    let store = state.open_store()?;
    for key in new {
        let meta = ItemMeta::new(active.info.id, ItemKind::KnownHost);
        let payload = ItemPayload::KnownHost(key);
        store
            .put_item(&active.unlocked, &meta, &payload)
            .map_err(|e| sync::explain(&store, active, &e))?;
        active.index.insert(meta, payload);
    }
    for meta in gone {
        store
            .delete_item(active.info.id, &meta)
            .map_err(|e| sync::explain(&store, active, &e))?;
        active.index.remove(meta.id);
    }
    Ok(())
}

/// What to save and what to delete, as the vault is now.
fn changes(
    active: &ActiveVault,
    update: &ProvenUpdate,
) -> Result<(Vec<KnownHost>, Vec<ItemMeta>), String> {
    let saved: Vec<(ItemMeta, KnownHost)> = active
        .index
        .known_hosts()
        .map(|(m, k)| (*m, k.clone()))
        .collect();
    let servers: Vec<(ItemId, Host)> = update
        .new_keys()
        .iter()
        .chain(update.gone_keys())
        .filter_map(|k| k.server)
        .filter_map(|id| Some((id, active.index.complete_host(id)?)))
        .collect();
    let trust = TrustSnapshot::new(
        saved.iter().map(|(_, k)| k.clone()).collect(),
        load_user_known_hosts(),
    )
    .with_addresses_of(&servers);
    if !update.still_holds(&trust) {
        return Err("the trusted keys of this server changed meanwhile; connect again".to_owned());
    }
    let same = |a: &KnownHost, b: &KnownHost| {
        (&a.pattern, a.port, &a.public_key, a.marker)
            == (&b.pattern, b.port, &b.public_key, b.marker)
    };
    let new: Vec<KnownHost> = update
        .new_keys()
        .iter()
        .filter(|k| !saved.iter().any(|(_, s)| same(s, k)))
        .cloned()
        .collect();
    let gone = if update.new_keys().is_empty() {
        saved
            .iter()
            .filter(|(_, s)| update.gone_keys().iter().any(|g| same(s, g)))
            .map(|(m, _)| *m)
            .collect()
    } else {
        Vec::new()
    };
    Ok((new, gone))
}
