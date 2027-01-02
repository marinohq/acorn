//! Folder sync, and opening a vault that already exists somewhere else.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use core_domain::{ItemMeta, VaultId, VaultInfo};
use core_store::{StoreError, VaultIndex, VaultStore};
use core_sync::{
    Accept, FolderContents, Outgoing, SyncError, SyncReport, join_vault, merge_folder, read_folder,
    vaults_in_folder,
};
use secrecy::SecretString;
use serde::Serialize;
use tauri::State;

use crate::{ActiveVault, AppState, VaultStatusDto, current_status, open_vault, user_home};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SyncResultDto {
    /// The folder went back to an earlier state. Nothing was synced; the user has to decide.
    older: bool,
    /// So many items here would have been deleted that nothing was synced either.
    would_delete: Option<usize>,
    /// Why the server can't be signed in to until the user does something.
    refused: Option<String>,
    sent: usize,
    received: usize,
    conflicts: usize,
    ignored_files: usize,
    /// The damaged ones among them, by name. Another computer may write them again.
    damaged_files: Vec<String>,
    /// Why the folder couldn't be written, if the rest still counts. The next sync tries again.
    not_written: Option<String>,
    /// The master password set on another computer now applies here too.
    password_changed: bool,
    /// The same for the recovery key.
    recovery_changed: bool,
    /// So many computers synced before, and their files aren't there or can't be read.
    missing_computers: usize,
}

/// A computer that syncs this vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SyncComputerDto {
    name: Option<String>,
    /// Milliseconds since 1970, by its own clock.
    wrote_at: Option<i64>,
    is_this: bool,
    /// It synced before, and its file isn't in the folder.
    missing: bool,
    /// Of a missing one, to say which the user gives up.
    id: Option<String>,
}

/// Those of the last sync, until the vault is locked. Their names aren't written to this disk.
#[derive(Default)]
pub(crate) struct Computers(Mutex<Known>);

/// Behind one lock: what the user gives up has to be what the page shows.
#[derive(Default)]
struct Known {
    all: Vec<SyncComputerDto>,
    missing: Vec<[u8; 16]>,
}

impl Computers {
    pub(crate) fn keep(&self, report: &SyncReport) {
        if let Ok(mut known) = self.0.lock() {
            let here = report.computers.iter().filter(|c| !c.missing);
            known.all = here
                .map(|c| SyncComputerDto {
                    name: c.name.clone(),
                    wrote_at: c.wrote_at.map(|t| t.0),
                    is_this: c.is_this,
                    missing: false,
                    id: None,
                })
                .chain(report.missing.iter().map(|id| SyncComputerDto {
                    name: None,
                    wrote_at: None,
                    is_this: false,
                    missing: true,
                    id: Some(hex(id)),
                }))
                .collect();
            known.missing.clone_from(&report.missing);
        }
    }

    pub(crate) fn clear(&self) {
        if let Ok(mut known) = self.0.lock() {
            *known = Known::default();
        }
    }
}

fn hex(id: &[u8; 16]) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

#[tauri::command]
pub(crate) fn sync_computers(state: State<'_, AppState>) -> Vec<SyncComputerDto> {
    let known = state.computers.0.lock();
    known.map(|k| k.all.clone()).unwrap_or_default()
}

/// The user says that the computers whose files are missing won't come back.
#[tauri::command(async)]
pub(crate) fn sync_forget_missing(
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<(), String> {
    let vault_id = open_vault_id(&state)?;
    let mut known = state.computers.0.lock().map_err(|e| e.to_string())?;
    // A sync meanwhile can have found others to be missing. Nobody was asked about those.
    let chosen = |id: &[u8; 16]| ids.contains(&hex(id));
    let gone: Vec<_> = known.missing.iter().copied().filter(chosen).collect();
    state
        .open_store()?
        .forget_sync_devices(vault_id, &gone)
        .map_err(|e| e.to_string())?;
    known.missing.retain(|id| !gone.contains(id));
    known
        .all
        .retain(|c| c.id.as_ref().is_none_or(|id| !ids.contains(id)));
    Ok(())
}

impl SyncResultDto {
    /// The folder went back in time.
    fn older() -> Self {
        Self {
            older: true,
            ..Self::from_report(SyncReport::default())
        }
    }

    /// The same if the user has to decide about something first.
    pub(crate) fn question(e: SyncError) -> Result<Self, SyncError> {
        match e {
            SyncError::RollbackDetected { .. } => Ok(Self::older()),
            SyncError::ManyDeletions { deleted, .. } => Ok(Self {
                would_delete: Some(deleted),
                ..Self::from_report(SyncReport::default())
            }),
            e => Err(e),
        }
    }

    pub(crate) fn refused(why: String) -> Self {
        Self {
            refused: Some(why),
            ..Self::from_report(SyncReport::default())
        }
    }

    pub(crate) fn from_report(r: SyncReport) -> Self {
        Self {
            older: false,
            would_delete: None,
            refused: None,
            sent: r.sent,
            received: r.received,
            conflicts: r.conflicts,
            ignored_files: r.ignored_files,
            damaged_files: r.damaged,
            not_written: r.not_written,
            password_changed: r.password_changed,
            recovery_changed: r.recovery_changed,
            missing_computers: r.missing.len(),
        }
    }
}

/// What the user typed, as a full path. A relative one would depend on where Acorn was started.
fn folder_path(typed: &str) -> Result<PathBuf, String> {
    let typed = typed.trim();
    let path = match typed.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => user_home()
            .ok_or_else(|| "no home folder found".to_owned())?
            .join(rest.trim_start_matches(['/', '\\'])),
        _ => PathBuf::from(typed),
    };
    if !path.is_absolute() {
        return Err("enter the full path of the folder".to_owned());
    }
    if !path.is_dir() {
        return Err(format!("{} is not a folder", path.display()));
    }
    Ok(path)
}

/// Read all items again. Needed after a sync, and after another program changed them.
pub(crate) fn reload(store: &VaultStore, active: &mut ActiveVault) -> Result<(), String> {
    let items = store
        .list_items(&active.unlocked)
        .map_err(|e| e.to_string())?;
    active.index = VaultIndex::from_items(items);
    active.credentials_changed();
    Ok(())
}

/// [`reload`], if `acorn-tui` or another program wrote to the database since the last look.
pub(crate) fn reload_if_changed(state: &AppState, active: &mut ActiveVault) -> Result<(), String> {
    let store = state.open_store()?;
    if store.changed_elsewhere().map_err(|e| e.to_string())? {
        reload(&store, active)?;
    }
    Ok(())
}

/// The metadata for saving a form over the item it was opened with. `revision` is the item's
/// from back then: if it has another one now, a sync, `acorn-tui` or another window changed it.
pub(crate) fn after(now: Option<&ItemMeta>, revision: Option<u64>) -> Result<ItemMeta, String> {
    let now = now.ok_or("This was deleted in the meantime. Nothing was saved.")?;
    if revision != Some(now.revision) {
        return Err(CHANGED.to_owned());
    }
    Ok(now.bumped())
}

const CHANGED: &str = "This was changed in the meantime, by a sync or another program. Nothing was \
                       saved. Open it again to see the newer version.";

/// Why an item was not stored. If another program was faster, the newer items are read first, so
/// that the next try can work.
pub(crate) fn explain(store: &VaultStore, active: &mut ActiveVault, e: &StoreError) -> String {
    if !matches!(e, StoreError::ItemChangedElsewhere(_)) {
        return e.to_string();
    }
    match reload(store, active) {
        Ok(()) => CHANGED.to_owned(),
        Err(e) => e,
    }
}

/// One sync at a time. A drive that hangs holds up only the next sync.
static SYNCING: Mutex<()> = Mutex::new(());

#[tauri::command(async)]
pub(crate) fn sync_folder_now(
    state: State<'_, AppState>,
    folder_path: String,
    accept_older: bool,
    accept_deletions: bool,
) -> Result<SyncResultDto, String> {
    let folder = self::folder_path(&folder_path)?;
    let _one = match SYNCING.try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => {
            return Err("a sync is still running".to_owned());
        }
    };
    let accept = Accept {
        older: accept_older,
        deletions: accept_deletions,
    };
    let locked = state.locks.subscribe();
    match sync(&state, &folder, accept, Outgoing::write) {
        Ok(report) => {
            // A lock meanwhile has cleared them.
            if !locked.has_changed().unwrap_or(true) {
                state.computers.keep(&report);
            }
            Ok(SyncResultDto::from_report(report))
        }
        Err(e) => SyncResultDto::question(e).map_err(|e| e.to_string()),
    }
}

fn other(e: impl Into<String>) -> SyncError {
    SyncError::Io(std::io::Error::other(e.into()))
}

pub(crate) fn not_open() -> String {
    "vault is locked".to_owned()
}

pub(crate) fn open_vault_id(state: &AppState) -> Result<VaultId, String> {
    let guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    Ok(guard.as_ref().ok_or_else(not_open)?.info.id)
}

/// Settle what was read with the open vault, and read the vault's items again. The second result
/// says whether that worked: the items have changed here in any case.
pub(crate) fn settle(
    state: &AppState,
    vault_id: VaultId,
    contents: FolderContents,
    accept: Accept,
) -> Result<(Outgoing, Result<(), SyncError>), SyncError> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| other("state lock poisoned"))?;
    let active = guard
        .as_mut()
        .filter(|a| a.info.id == vault_id)
        .ok_or_else(|| other(not_open()))?;
    let store = state.open_store().map_err(other)?;
    let outgoing = merge_folder(&store, &active.unlocked, contents, accept)?;
    let reloaded = reload(&store, active).map_err(other);
    Ok((outgoing, reloaded))
}

/// The folder may be on a slow or broken drive, so it is read and written without holding the
/// vault or the database: the window goes on, and the vault can be locked.
fn sync(
    state: &AppState,
    folder: &Path,
    accept: Accept,
    write: impl FnOnce(&Outgoing) -> Result<(), SyncError>,
) -> Result<SyncReport, SyncError> {
    let vault_id = open_vault_id(state).map_err(other)?;
    let contents = read_folder(folder, vault_id)?;
    let (outgoing, reloaded) = settle(state, vault_id, contents, accept)?;
    let written = reloaded.and_then(|()| write(&outgoing));
    let store = state.open_store().map_err(other)?;
    outgoing.finish(&store, written)
}

#[derive(Serialize)]
pub(crate) struct FolderVaultDto {
    id: String,
    name: String,
}

impl From<&VaultInfo> for FolderVaultDto {
    fn from(v: &VaultInfo) -> Self {
        Self {
            id: v.id.to_string(),
            name: v.name.to_string(),
        }
    }
}

/// Vaults another computer put in a sync folder.
#[tauri::command(async)]
pub(crate) fn sync_folder_vaults(folder_path: String) -> Result<Vec<FolderVaultDto>, String> {
    let folder = self::folder_path(&folder_path)?;
    let found = vaults_in_folder(&folder).map_err(|e| e.to_string())?;
    Ok(found.iter().map(FolderVaultDto::from).collect())
}

/// Open one of them here. Only on a computer without a vault.
#[tauri::command(async)]
pub(crate) fn sync_join(
    state: State<'_, AppState>,
    folder_path: String,
    vault_id: String,
    master_password: String,
) -> Result<VaultStatusDto, String> {
    let locks = state.lock_count();
    let password = SecretString::from(master_password);
    let folder = self::folder_path(&folder_path)?;
    let id: VaultId = vault_id.parse().map_err(|_| "unknown vault".to_owned())?;
    let (info, unlocked, items, not_written) = {
        let store = state.open_store()?;
        if !store.list_vaults().map_err(|e| e.to_string())?.is_empty() {
            return Err("this computer already has a vault".to_owned());
        }
        let (info, unlocked, report) =
            join_vault(&store, &folder, id, &password).map_err(|e| e.to_string())?;
        let items = store.list_items(&unlocked).map_err(|e| e.to_string())?;
        (info, unlocked, items, report.not_written)
    };
    open_vault(&state, locks, info, unlocked, items)?;
    Ok(VaultStatusDto {
        not_written,
        ..current_status(&state)?
    })
}

/// Use the vault that an older `acorn-tui` made in its own folder. Asked for by the user.
#[tauri::command(async)]
pub(crate) fn vault_use_old(state: State<'_, AppState>) -> Result<VaultStatusDto, String> {
    let old = core_platform::old_tui_vault().ok_or_else(|| "it is no longer there".to_owned())?;
    state.replace_empty_store(&old)?;
    current_status(&state)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use core_domain::{Host, Hostname, ItemKind, ItemPayload, Label};
    use uuid::Uuid;

    use super::*;
    use crate::import::tests::open_state;

    fn add(state: &AppState, label: &str) -> ItemMeta {
        let mut guard = state.active.lock().unwrap();
        let active = guard.as_mut().unwrap();
        let meta = ItemMeta::new(active.info.id, ItemKind::Host);
        let host = Host::new(
            Label::new(label).unwrap(),
            Hostname::new("h.example").unwrap(),
        );
        crate::import::store_item(state, active, meta, ItemPayload::Host(host)).unwrap();
        meta
    }

    fn labels(state: &AppState) -> Vec<String> {
        let guard = state.active.lock().unwrap();
        let mut all: Vec<_> = guard
            .as_ref()
            .unwrap()
            .index
            .hosts()
            .map(|(_, h)| h.label.to_string())
            .collect();
        all.sort();
        all
    }

    /// Review R10 and R4b.
    #[test]
    fn a_drive_that_hangs_or_fails_holds_up_nothing_else() {
        let home = std::env::temp_dir().join(format!("acorn-sync-{}", Uuid::now_v7()));
        let folder = home.join("folder");
        std::fs::create_dir_all(&folder).unwrap();
        let state = open_state(&home);
        add(&state, "web");

        // While the folder is written, the vault and the database are free.
        sync(&state, &folder, Accept::default(), |out| {
            add(&state, "added meanwhile");
            assert!(state.active.try_lock().is_ok());
            out.write()
        })
        .unwrap();
        assert_eq!(labels(&state), ["added meanwhile", "web"]);

        // Somebody else's change arrives although the folder can't be written.
        let vault_id = {
            let guard = state.active.lock().unwrap();
            let active = guard.as_ref().unwrap();
            let store = state.open_store().unwrap();
            let other = VaultStore::open_in_memory().unwrap();
            let (info, header) = store.get_vault(active.info.id).unwrap();
            other.create_vault(&info, &header).unwrap();
            core_sync::sync_vault(&other, &active.unlocked, &folder, Accept::default()).unwrap();
            let meta = ItemMeta::new(info.id, ItemKind::Host);
            let host = Host::new(
                Label::new("from elsewhere").unwrap(),
                Hostname::new("h.example").unwrap(),
            );
            let host = ItemPayload::Host(host);
            other.put_item(&active.unlocked, &meta, &host).unwrap();
            core_sync::sync_vault(&other, &active.unlocked, &folder, Accept::default()).unwrap();
            info.id
        };
        let failed = sync(&state, &folder, Accept::default(), |_| {
            Err(SyncError::Io(std::io::Error::other("full")))
        });
        // Not an error: the page has to show what arrived, and say what didn't work.
        let report = failed.unwrap();
        assert_eq!(report.received, 1);
        assert!(report.not_written.is_some_and(|why| why.contains("full")));
        assert_eq!(labels(&state), ["added meanwhile", "from elsewhere", "web"]);

        // Locked in between: nothing is merged, nothing hangs.
        assert!(folder.join(vault_id.to_string()).is_dir());
        assert!(state.active.lock().unwrap().take().is_some());
        assert!(sync(&state, &folder, Accept::default(), Outgoing::write).is_err());
        drop(state);
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// Review R11.
    #[test]
    fn what_another_program_changed_is_seen() {
        let home = std::env::temp_dir().join(format!("acorn-sync-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&home).unwrap();
        let state = open_state(&home);
        let meta = add(&state, "web");
        {
            let guard = state.active.lock().unwrap();
            let tui = VaultStore::open(&state.db_path).unwrap();
            tui.delete_item(guard.as_ref().unwrap().info.id, &meta)
                .unwrap();
        }
        assert_eq!(labels(&state), ["web"]);
        reload_if_changed(&state, state.active.lock().unwrap().as_mut().unwrap()).unwrap();
        assert!(labels(&state).is_empty());

        // A form that was opened before the change is refused, and the newer item is read.
        let old = add(&state, "opened in a form");
        let mut guard = state.active.lock().unwrap();
        let active = guard.as_mut().unwrap();
        let tui = VaultStore::open(&state.db_path).unwrap();
        let (_, payload) = tui.get_item(&active.unlocked, old.id).unwrap().unwrap();
        tui.put_item(&active.unlocked, &old.bumped(), &payload)
            .unwrap();
        let store = state.open_store().unwrap();
        let meta = after(Some(&old), Some(old.revision)).unwrap();
        let e = store
            .put_item(&active.unlocked, &meta, &payload)
            .unwrap_err();
        assert_eq!(explain(&store, active, &e), CHANGED);
        let now = active.index.host(old.id).map(|(m, _)| m);
        assert_eq!(now.unwrap().revision, old.revision + 1);
        assert!(after(now, Some(old.revision)).is_err() && after(now, None).is_err());
        assert!(after(now, Some(old.revision + 1)).is_ok());
        assert!(after(None, Some(1)).is_err());
        drop(store);
        drop(tui);
        drop(guard);
        drop(state);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_folder_must_be_given_in_full_and_exist() {
        assert!(folder_path("vault").is_err());
        assert!(folder_path("").is_err());
        assert!(folder_path("/no/such/folder/here").is_err());
        let dir = std::env::temp_dir();
        let typed = format!(" {} ", dir.display());
        assert_eq!(folder_path(&typed).as_deref(), Ok(dir.as_path()));
        if let Some(home) = crate::user_home().filter(|h| h.is_dir()) {
            assert_eq!(folder_path("~/").as_deref(), Ok(home.as_path()));
        }
    }

    /// A password that just worked was lost if `acorn-tui` had changed the host meanwhile.
    #[test]
    fn a_password_is_saved_to_a_host_that_changed_elsewhere() {
        let home = std::env::temp_dir().join(format!("acorn-save-{}", Uuid::now_v7()));
        std::fs::create_dir(&home).unwrap();
        let state = open_state(&home);
        let old = add(&state, "web");
        {
            let guard = state.active.lock().unwrap();
            let unlocked = &guard.as_ref().unwrap().unlocked;
            let tui = VaultStore::open(&state.db_path).unwrap();
            let host = Host::new(
                Label::new("renamed").unwrap(),
                Hostname::new("host.example").unwrap(),
            );
            tui.put_item(unlocked, &old.bumped(), &ItemPayload::Host(host))
                .unwrap();
        }
        let name = core_domain::Username::new("ada").unwrap();
        crate::auth_prompt::save_host_password(&state, old.id, name, "pw".into()).unwrap();
        let guard = state.active.lock().unwrap();
        let (meta, host) = guard.as_ref().unwrap().index.host(old.id).unwrap();
        assert_eq!((host.label.as_str(), meta.revision), ("renamed", 3));
        assert!(host.credential.is_some());
        drop(guard);
        drop(state);
        std::fs::remove_dir_all(home).unwrap();
    }
}
