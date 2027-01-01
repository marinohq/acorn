//! Import hosts, trusted keys and (only when asked) private keys from `~/.ssh`, and servers
//! from files other SSH apps wrote.

use std::path::{Path, PathBuf};

use core_domain::{
    Credential, CredentialSecret, Host, ItemId, ItemKind, ItemMeta, ItemPayload, Label, Timestamp,
};
use core_ssh::{KeyProblem, KnownHostsFile, check_private_key};
use core_sshconfig::{
    DomainImport, OtherApp, ParseOptions, StdConfigFs, default_config_path,
    load as load_ssh_config, only_new, plan_import, read_other_app,
};
use core_store::VaultIndex;
use secrecy::SecretString;
use serde::Serialize;
use tauri::State;

use crate::{ActiveVault, AppState, user_home};

/// Private keys are a few KiB; anything bigger is not one.
const MAX_KEY_BYTES: u64 = 64 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct KeyFileDto {
    path: String,
    host_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImportReportDto {
    hosts_imported: usize,
    known_hosts_imported: usize,
    warnings: Vec<String>,
    /// Keys the hosts use. Listed by path only; none has been read.
    key_files: Vec<KeyFileDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct KeyImportDto {
    keys_imported: usize,
    skipped: Vec<String>,
}

fn read_config(home: &Path, warnings: &mut Vec<String>) -> Vec<DomainImport> {
    let path = default_config_path(home);
    if !path.exists() {
        return Vec::new();
    }
    let opts = ParseOptions {
        home_dir: Some(home.to_owned()),
        ssh_dir: Some(home.join(".ssh")),
        local_user: std::env::var("USER").ok(),
        ..ParseOptions::default()
    };
    match load_ssh_config(&path, &StdConfigFs, &opts) {
        Ok(parsed) => {
            let resolved = parsed.resolve_all();
            let (hosts, invalid) = resolved.to_domain();
            warnings.extend(
                resolved
                    .warnings
                    .iter()
                    .chain(&invalid)
                    .map(ToString::to_string),
            );
            hosts
        }
        Err(e) => {
            warnings.push(format!("ssh config: {e}"));
            Vec::new()
        }
    }
}

fn vault_hosts(index: &VaultIndex) -> Vec<(ItemId, Host)> {
    index.hosts().map(|(m, h)| (m.id, h.clone())).collect()
}

/// Keys that exist and that at least one host without a credential would use.
fn usable_keys(index: &VaultIndex, imports: &[DomainImport]) -> Vec<(PathBuf, Vec<ItemId>)> {
    plan_import(imports, &vault_hosts(index))
        .key_files
        .into_iter()
        .filter_map(|k| {
            let hosts: Vec<ItemId> = k
                .hosts
                .into_iter()
                .filter(|id| index.host(*id).is_some_and(|(_, h)| h.credential.is_none()))
                .collect();
            (!hosts.is_empty() && k.path.is_file()).then_some((k.path, hosts))
        })
        .collect()
}

pub(crate) fn store_item(
    state: &AppState,
    active: &mut ActiveVault,
    meta: ItemMeta,
    payload: ItemPayload,
) -> Result<(), String> {
    state
        .open_store()?
        .put_item(&active.unlocked, &meta, &payload)
        .map_err(|e| e.to_string())?;
    active.index.insert(meta, payload);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn import_openssh_defaults(
    state: State<'_, AppState>,
) -> Result<ImportReportDto, String> {
    let home = user_home().ok_or_else(|| "Could not find your home folder".to_owned())?;
    import_from(&state, &home)
}

fn import_from(state: &AppState, home: &Path) -> Result<ImportReportDto, String> {
    let mut warnings = Vec::new();
    let imports = read_config(home, &mut warnings);
    let known = KnownHostsFile::try_load(&home.join(".ssh").join("known_hosts"))
        .unwrap_or_else(|e| {
            warnings.push(format!(
                "~/.ssh/known_hosts could not be read, so no server keys were imported: {e}"
            ));
            KnownHostsFile::empty()
        })
        .to_domain_known_hosts(Timestamp::now())
        .imported;

    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    crate::sync::reload_if_changed(state, active)?;
    let plan = plan_import(&imports, &vault_hosts(&active.index));
    warnings.extend(plan.warnings.iter().map(ToString::to_string));

    let hosts_imported = plan.hosts.len();
    for (id, host) in plan.hosts {
        let mut meta = ItemMeta::new(active.info.id, ItemKind::Host);
        meta.id = id;
        store_item(state, active, meta, ItemPayload::Host(host))?;
    }
    let mut known_hosts_imported = 0;
    for kh in known {
        let present = active.index.known_hosts().any(|(_, k)| {
            k.pattern == kh.pattern
                && k.port == kh.port
                && k.public_key == kh.public_key
                && k.marker == kh.marker
        });
        if !present {
            let meta = ItemMeta::new(active.info.id, ItemKind::KnownHost);
            store_item(state, active, meta, ItemPayload::KnownHost(kh))?;
            known_hosts_imported += 1;
        }
    }
    let key_files = usable_keys(&active.index, &imports)
        .into_iter()
        .map(|(path, hosts)| KeyFileDto {
            path: path.display().to_string(),
            host_count: hosts.len(),
        })
        .collect();
    Ok(ImportReportDto {
        hosts_imported,
        known_hosts_imported,
        warnings,
        key_files,
    })
}

/// Encrypt the key files offered by the last import into the vault and link them to
/// their hosts. The list is worked out again here, so the webview can't name a path.
#[tauri::command(async)]
pub(crate) fn import_key_files(state: State<'_, AppState>) -> Result<KeyImportDto, String> {
    let home = user_home().ok_or_else(|| "Could not find your home folder".to_owned())?;
    import_keys_from(&state, &home)
}

fn import_keys_from(state: &AppState, home: &Path) -> Result<KeyImportDto, String> {
    let imports = read_config(home, &mut Vec::new());
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    crate::sync::reload_if_changed(state, active)?;
    let mut report = KeyImportDto {
        keys_imported: 0,
        skipped: Vec::new(),
    };
    for (path, hosts) in usable_keys(&active.index, &imports) {
        let private_key = match read_key(&path) {
            Ok(key) => key,
            Err(reason) => {
                report.skipped.push(format!("{}: {reason}", path.display()));
                continue;
            }
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let credential = Credential {
            label: Label::new(name.as_ref())
                .or_else(|_| Label::new("Imported key"))
                .map_err(|e| e.to_string())?,
            username: None,
            secret: CredentialSecret::PrivateKey {
                private_key,
                passphrase: None,
                certificate: None,
            },
            replaces: None,
            newer: core_domain::Newer::default(),
        };
        let meta = ItemMeta::new(active.info.id, ItemKind::Credential);
        store_item(state, active, meta, ItemPayload::Credential(credential))?;
        for id in hosts {
            let Some((host_meta, host)) = active.index.host(id) else {
                continue;
            };
            let (host_meta, mut host) = (host_meta.bumped(), host.clone());
            host.credential = Some(meta.id);
            store_item(state, active, host_meta, ItemPayload::Host(host))?;
        }
        report.keys_imported += 1;
    }
    Ok(report)
}

fn read_key(path: &Path) -> Result<SecretString, &'static str> {
    let size = std::fs::metadata(path)
        .map_err(|_| "could not be read")?
        .len();
    if size > MAX_KEY_BYTES {
        return Err("is too large to be a private key");
    }
    let key = std::fs::read_to_string(path)
        .map(SecretString::from)
        .map_err(|_| "could not be read")?;
    check_private_key(&key, None).map_err(|problem| match problem {
        KeyProblem::NeedsPassphrase => "has a passphrase; add it in Keychain",
        KeyProblem::SecurityKey => "belongs to a hardware security key; sign in with the SSH agent",
        KeyProblem::WrongPassphrase | KeyProblem::Unreadable => "is not a supported private key",
    })?;
    Ok(key)
}

/// Bigger than any list of servers.
const MAX_LIST_BYTES: u64 = 8 * 1024 * 1024;
/// WindTerm calls its file `user.sessions`.
const LIST_KINDS: [&str; 4] = ["reg", "mxtsessions", "sessions", "csv"];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OtherHostDto {
    name: String,
    address: String,
    port: u16,
    username: Option<String>,
}

/// What a file from another app holds. Never its passwords: this goes to the page.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OtherAppDto {
    source: &'static str,
    hosts: Vec<OtherHostDto>,
    already_there: usize,
    skipped: Vec<String>,
    secrets_ignored: usize,
}

fn is_list(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| LIST_KINDS.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

fn lists_in(home: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for folder in ["Downloads", "Desktop", "Documents", ""] {
        let Ok(entries) = std::fs::read_dir(home.join(folder)) else {
            continue;
        };
        for path in entries.flatten().map(|e| e.path()) {
            if is_list(&path) && path.is_file() {
                let time = path.metadata().and_then(|m| m.modified()).ok();
                found.push((time, path.display().to_string()));
            }
        }
    }
    found.sort_by(|a, b| b.cmp(a));
    found.into_iter().take(8).map(|(_, path)| path).collect()
}

/// Files that could be exports of other apps, newest first. Only their names are looked at.
#[tauri::command(async)]
pub(crate) fn other_app_files(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    crate::remote::must_be_open(&state)?;
    Ok(user_home().map(|home| lists_in(&home)).unwrap_or_default())
}

fn read_list(path: &str) -> Result<OtherApp, String> {
    let path = match (path.trim().strip_prefix("~/"), user_home()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(path.trim()),
    };
    if !is_list(&path) {
        return Err("choose a .reg, .mxtsessions, .sessions or .csv file".to_owned());
    }
    let meta = std::fs::metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_file() || meta.len() > MAX_LIST_BYTES {
        return Err("that file is too large to be a list of servers".to_owned());
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    read_other_app(&decode(&bytes))
}

/// The Windows registry editor writes UTF-16.
fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .as_chunks()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn new_in(active: &ActiveVault, found: Vec<Host>) -> (Vec<Host>, usize) {
    let existing: Vec<Host> = active.index.hosts().map(|(_, h)| h.clone()).collect();
    only_new(found, &existing)
}

/// Look into a file another app wrote, without saving anything.
#[tauri::command(async)]
pub(crate) fn other_app_read(
    state: State<'_, AppState>,
    path: String,
) -> Result<OtherAppDto, String> {
    look_into(&state, &path)
}

fn look_into(state: &AppState, path: &str) -> Result<OtherAppDto, String> {
    crate::remote::must_be_open(state)?;
    let found = read_list(path)?;
    let guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_ref().ok_or_else(|| "vault is locked".to_owned())?;
    let (hosts, already_there) = new_in(active, found.hosts);
    Ok(OtherAppDto {
        source: found.source,
        hosts: hosts
            .iter()
            .map(|h| OtherHostDto {
                name: h.label.to_string(),
                address: h.hostname.to_string(),
                port: h.port.get(),
                username: h.username.as_ref().map(ToString::to_string),
            })
            .collect(),
        already_there,
        skipped: found.skipped,
        secrets_ignored: found.secrets_ignored,
    })
}

/// Save every new server in the file. Returns how many there were.
#[tauri::command(async)]
pub(crate) fn other_app_import(state: State<'_, AppState>, path: String) -> Result<usize, String> {
    save_list(&state, &path)
}

fn save_list(state: &AppState, path: &str) -> Result<usize, String> {
    crate::remote::must_be_open(state)?;
    let found = read_list(path)?;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    crate::sync::reload_if_changed(state, active)?;
    let (hosts, _) = new_in(active, found.hosts);
    let count = hosts.len();
    for host in hosts {
        let meta = ItemMeta::new(active.info.id, ItemKind::Host);
        store_item(state, active, meta, ItemPayload::Host(host))?;
    }
    Ok(count)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod tests {
    use std::time::{Duration, Instant};

    use core_domain::{VaultId, VaultInfo};
    use core_vault::{AutoLock, KdfParams, create_vault};

    use super::*;

    pub(crate) const MASTER: &str = "test-master-password";

    pub(crate) fn open_state(home: &Path) -> AppState {
        let state = AppState::new(home.join("vault.db"));
        let info = VaultInfo {
            id: VaultId::new(),
            name: Label::new("v").unwrap(),
            created_at: Timestamp::now(),
        };
        let (header, unlocked, _) = create_vault(
            info.id,
            &SecretString::from(MASTER),
            KdfParams::owasp_floor(),
        )
        .unwrap();
        state
            .open_store()
            .unwrap()
            .create_vault(&info, &header)
            .unwrap();
        *state.active.lock().unwrap() = Some(ActiveVault::new(
            info,
            unlocked,
            VaultIndex::default(),
            AutoLock::new(Duration::from_secs(60), Instant::now()),
        ));
        state
    }

    /// Otherwise a locked Acorn would still tell which files there are.
    #[test]
    fn a_locked_vault_looks_into_no_file() {
        let home = std::env::temp_dir().join(format!("acorn-locked-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&home).unwrap();
        let state = open_state(&home);
        *state.active.lock().unwrap() = None;
        for result in [
            look_into(&state, "/no/such/file").map(|_| ()),
            save_list(&state, "/no/such/file").map(|_| ()),
        ] {
            assert_eq!(result.unwrap_err(), "vault is locked");
        }
        drop(state);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn servers_from_other_apps_without_their_passwords() {
        let home = std::env::temp_dir().join(format!("acorn-lists-{}", std::process::id()));
        let downloads = home.join("Downloads");
        std::fs::create_dir_all(&downloads).unwrap();
        let state = open_state(&home);
        let csv = downloads.join("export.csv");
        std::fs::write(
            &csv,
            "Label,Hostname/IP,Port,Username,Password\nweb,web.example,22,me,hunter2\n",
        )
        .unwrap();
        // regedit writes UTF-16 with a byte order mark.
        let reg = "\u{feff}[HKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions\\db]\r\n\"HostName\"=\"db.example\"\r\n";
        let bytes: Vec<u8> = reg.encode_utf16().flat_map(u16::to_le_bytes).collect();
        std::fs::write(downloads.join("putty.REG"), bytes).unwrap();
        std::fs::write(downloads.join("notes.txt"), "x").unwrap();
        assert_eq!(lists_in(&home).len(), 2);

        let csv = csv.display().to_string();
        let seen = look_into(&state, &csv).unwrap();
        assert_eq!((seen.hosts.len(), seen.secrets_ignored), (1, 1));
        assert!(!serde_json::to_string(&seen).unwrap().contains("hunter2"));
        assert_eq!(save_list(&state, &csv).unwrap(), 1);
        assert_eq!(save_list(&state, &csv).unwrap(), 0, "never twice");
        assert_eq!(look_into(&state, &csv).unwrap().already_there, 1);
        let reg = downloads.join("putty.REG").display().to_string();
        assert_eq!(look_into(&state, &reg).unwrap().hosts[0].name, "db");
        for bad in ["/etc/passwd", "", "missing.csv"] {
            assert!(look_into(&state, bad).is_err(), "{bad}");
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn imports_jump_hosts_and_keys_once() {
        let home = std::env::temp_dir().join(format!("acorn-import-{}", std::process::id()));
        let ssh = home.join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        std::fs::write(
            ssh.join("config"),
            "Host edge\n  HostName edge.example\n  IdentityFile ~/.ssh/id_locked\n\
             Host db\n  HostName 10.0.0.5\n  ProxyJump edge\n  IdentityFile ~/.ssh/id_db\n\
             Host gone\n  IdentityFile ~/.ssh/missing\n",
        )
        .unwrap();
        for (name, pass) in [("id_db", ""), ("id_locked", "a passphrase")] {
            let ok = std::process::Command::new("ssh-keygen")
                .args(["-q", "-t", "ed25519", "-N", pass, "-f"])
                .arg(ssh.join(name))
                .status()
                .unwrap();
            assert!(ok.success());
        }

        let state = open_state(&home);

        let report = import_from(&state, &home).unwrap();
        assert_eq!(report.hosts_imported, 3);
        assert_eq!(
            report.key_files.len(),
            2,
            "only files that exist are offered"
        );
        let keys = import_keys_from(&state, &home).unwrap();
        assert_eq!(keys.keys_imported, 1);
        assert!(keys.skipped[0].contains("passphrase"), "{:?}", keys.skipped);

        let again = import_from(&state, &home).unwrap();
        assert_eq!(again.hosts_imported, 0);
        assert_eq!(import_keys_from(&state, &home).unwrap().keys_imported, 0);

        let guard = state.active.lock().unwrap();
        let index = &guard.as_ref().unwrap().index;
        let host = |label: &str| {
            index
                .hosts()
                .find(|(_, h)| h.label.as_str() == label)
                .unwrap()
        };
        assert_eq!(host("db").1.jump_hosts, [host("edge").0.id]);
        let cred = index.credential(host("db").1.credential.unwrap()).unwrap();
        assert_eq!(cred.1.label.as_str(), "id_db");
        assert!(host("edge").1.credential.is_none());
        drop(guard);
        let _ = std::fs::remove_dir_all(&home);
    }
}
