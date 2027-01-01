//! Encrypted vault sync through any folder the user already syncs (Syncthing, Git, iCloud Drive).
//!
//! Layout, under `<folder>/<vault id>/`:
//! - `vault.json`: name and header (wrapped keys), so another device can open the vault with the
//!   master password.
//! - `devices/<device id>.json`: a number that only grows, written by that device alone, to
//!   notice an older copy of the folder. Beside it, encrypted, the name of the device and when it
//!   wrote.
//! - `items/<item id>.json`: one encrypted item, or the marker that it was deleted.
//!
//! Every file carries an HMAC-SHA256 under a key derived from the vault key, so someone who can
//! only write to the folder can't add, change or delete anything.
//!
//! Each version of an item names the versions it replaces. So an older copy is told apart from
//! an edit made at the same time somewhere else, and no edit disappears. What comes out of two
//! such edits depends on nothing but the two, ids included: every device gets the same.
//! The rules and the reasons are in `localspace/decisions/0010-folder-sync-with-history.md`.
//!
//! Reading and writing the folder can take long, so [`read_folder`] and [`Outgoing::write`] need
//! neither the vault nor the database.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use core_domain::{ItemId, ItemMeta, ItemPayload, Timestamp, VaultId, VaultInfo};
use core_store::{
    ItemVersion, StoredItem, SyncChanges, SyncSnapshot, Tag, VaultStore, relabelled, same_content,
};
use core_vault::{SealedItem, UnlockedVault, VaultHeader, unlock_with_password};
use hmac::{Hmac, KeyInit, Mac};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::SyncError;

const FORMAT_VERSION: u16 = 3;
/// Said together with what is hashed, so a hash made for one purpose never fits another.
const ITEM_PREFIX: &[u8] = b"acorn/sync-item/v3";
const VAULT_PREFIX: &[u8] = b"acorn/sync-vault/v3";
const DEVICE_PREFIX: &[u8] = b"acorn/sync-device/v3";
const VERSION_PREFIX: &[u8] = b"acorn/sync-version/v3";
const MERGE_PREFIX: &[u8] = b"acorn/sync-merge/v3";
const COPY_PREFIX: &[u8] = b"acorn/sync-copy/v3";
/// No item comes close. Stops a planted file from filling memory.
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// The same for many planted files.
const MAX_FOLDER_BYTES: u64 = 256 * 1024 * 1024;
/// The same for how many files: empty ones have no size.
const MAX_FILES: usize = 100_000;

/// From this many on, and if it is at least half of the vault, deletions from another computer need
/// a yes. Fewer are everyday tidying.
const MANY_DELETIONS: usize = 5;

/// The most work a folder may ask for before its signatures can be checked. Acorn makes vaults with
/// 64 MiB and a few rounds; a planted header could ask for 4 GiB and take a small computer down.
const MAX_JOIN_M_KIB: u32 = 1024 * 1024;
const MAX_JOIN_T_COST: u32 = 16;

type HmacSha256 = Hmac<Sha256>;

#[derive(Serialize, Deserialize)]
struct Envelope {
    meta: ItemMeta,
    /// `None` for a deleted item.
    sealed: Option<SealedItem>,
    version: String,
    origin: String,
    replaces: Vec<String>,
    mac_hex: String,
}

#[derive(Serialize, Deserialize)]
struct VaultFile {
    format_version: u16,
    info: VaultInfo,
    header: VaultHeader,
    mac_hex: String,
}

#[derive(Serialize, Deserialize)]
struct DeviceFile {
    format_version: u16,
    sequence: u64,
    mac_hex: String,
    /// An encrypted [`About`]. Not under the MAC: it has its own check, and without it only the
    /// name is missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    about: Option<SealedItem>,
}

/// What a device says about itself to the others.
#[derive(Serialize, Deserialize)]
struct About {
    name: String,
    wrote_at: Timestamp,
}

impl About {
    fn open(
        vault: &UnlockedVault,
        device: &Tag,
        sequence: u64,
        sealed: Option<&SealedItem>,
    ) -> Option<Self> {
        let plain = vault.open_device(device, sequence, sealed?).ok()?;
        serde_json::from_slice(&plain).ok()
    }
}

/// A computer that syncs this vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncComputer {
    /// `None` if it has no name, or an Acorn from before they had one.
    pub name: Option<String>,
    /// When it last changed something in the folder, by its own clock.
    pub wrote_at: Option<Timestamp>,
    pub is_this: bool,
}

/// All that is needed to see which format a file has.
#[derive(Deserialize)]
struct FormatOnly {
    format_version: u16,
}

/// What a sync did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// How often this device has written to a folder.
    pub sequence: u64,
    pub sent: usize,
    pub received: usize,
    /// Items changed on two devices. The other version was kept as a separate item.
    pub conflicts: usize,
    /// Files that were left alone: those in `damaged`, and those that aren't ours, such as
    /// Syncthing's own conflict copies.
    pub ignored_files: usize,
    /// Files that can't be used and that this device has nothing better for. Another device that
    /// has the item writes it again at its next sync.
    pub damaged: Vec<String>,
    /// Files that couldn't be used and were written again from here.
    pub repaired: Vec<String>,
    /// Why the folder couldn't be written, after joining or after taking over a password or
    /// recovery key, which must be told all the same. The next sync tries again.
    pub not_written: Option<String>,
    /// The master password set on another device now applies here. The old one doesn't.
    pub password_changed: bool,
    /// The same for the recovery key.
    pub recovery_changed: bool,
    /// Every computer that wrote here, this one first and then the latest.
    pub computers: Vec<SyncComputer>,
}

/// One version of an item.
#[derive(Clone)]
struct Version {
    meta: ItemMeta,
    sealed: Option<SealedItem>,
    is: ItemVersion,
}

impl Version {
    fn stored(&self) -> StoredItem {
        (self.meta, self.sealed.clone())
    }
}

struct Signer<'a> {
    key: &'a [u8; 32],
}

impl Signer<'_> {
    fn mac(&self, prefix: &[u8]) -> Result<HmacSha256, SyncError> {
        let mut mac = HmacSha256::new_from_slice(self.key).map_err(|_| SyncError::Crypto)?;
        mac.update(prefix);
        Ok(mac)
    }

    /// The first half of the hash of `parts`, which all have a fixed length.
    fn tag(&self, prefix: &[u8], parts: &[&[u8]]) -> Result<Tag, SyncError> {
        let mut mac = self.mac(prefix)?;
        for part in parts {
            mac.update(part);
        }
        Ok(half(mac))
    }

    fn device(&self, vault_id: VaultId, id: &Tag, sequence: u64) -> Result<HmacSha256, SyncError> {
        let mut mac = self.mac(DEVICE_PREFIX)?;
        mac.update(vault_id.as_bytes());
        mac.update(id);
        mac.update(&sequence.to_be_bytes());
        Ok(mac)
    }

    fn vault(&self, info: &VaultInfo, header: &VaultHeader) -> Result<HmacSha256, SyncError> {
        let mut mac = self.mac(VAULT_PREFIX)?;
        mac.update(&json(&(info, header))?);
        Ok(mac)
    }

    /// Stands for what is stored: metadata, nonce and ciphertext.
    fn content(&self, meta: &ItemMeta, sealed: Option<&SealedItem>) -> Result<Tag, SyncError> {
        let mut mac = self.mac(VERSION_PREFIX)?;
        add_item(&mut mac, meta, sealed);
        Ok(half(mac))
    }

    fn item(
        &self,
        meta: &ItemMeta,
        sealed: Option<&SealedItem>,
        is: &ItemVersion,
    ) -> Result<HmacSha256, SyncError> {
        let mut mac = self.mac(ITEM_PREFIX)?;
        mac.update(&is.id);
        mac.update(&is.origin);
        mac.update(&(is.replaces.len() as u64).to_be_bytes());
        for tag in &is.replaces {
            mac.update(tag);
        }
        add_item(&mut mac, meta, sealed);
        Ok(mac)
    }

    fn check_item(&self, env: Envelope) -> Result<Version, SyncError> {
        let Envelope {
            meta,
            sealed,
            version,
            origin,
            replaces,
            mac_hex,
        } = env;
        if meta.deleted == sealed.is_some() {
            return Err(SyncError::CorruptEnvelope);
        }
        let is = ItemVersion {
            content: self.content(&meta, sealed.as_ref())?,
            id: from_hex(&version)?,
            origin: from_hex(&origin)?,
            replaces: replaces
                .iter()
                .map(|t| from_hex(t))
                .collect::<Result<_, _>>()?,
        };
        verify(self.item(&meta, sealed.as_ref(), &is)?, &mac_hex)
            .map_err(|()| SyncError::ItemAuthFailed)?;
        Ok(Version { meta, sealed, is })
    }

    fn envelope(&self, v: &Version) -> Result<Envelope, SyncError> {
        Ok(Envelope {
            meta: v.meta,
            sealed: v.sealed.clone(),
            version: to_hex(&v.is.id),
            origin: to_hex(&v.is.origin),
            replaces: v.is.replaces.iter().map(|t| to_hex(t)).collect(),
            mac_hex: finish(self.item(&v.meta, v.sealed.as_ref(), &v.is)?),
        })
    }
}

fn add_item(mac: &mut HmacSha256, meta: &ItemMeta, sealed: Option<&SealedItem>) {
    mac.update(meta.vault_id.as_bytes());
    mac.update(meta.id.as_bytes());
    mac.update(&meta.kind.as_u16().to_be_bytes());
    mac.update(&meta.schema_version.to_be_bytes());
    mac.update(&meta.revision.to_be_bytes());
    mac.update(&meta.created_at.0.to_be_bytes());
    mac.update(&meta.updated_at.0.to_be_bytes());
    mac.update(&[u8::from(meta.deleted)]);
    // The nonce has a fixed length and the ciphertext comes last, so nothing is ambiguous.
    if let Some(s) = sealed {
        mac.update(&s.nonce);
        mac.update(&s.ciphertext);
    }
}

fn half(mac: HmacSha256) -> Tag {
    let mut tag = [0; 16];
    tag.copy_from_slice(&mac.finalize().into_bytes()[..16]);
    tag
}

fn finish(mac: HmacSha256) -> String {
    to_hex(&mac.finalize().into_bytes())
}

fn verify(mac: HmacSha256, hex: &str) -> Result<(), ()> {
    let given = from_hex::<32>(hex).map_err(|_| ())?;
    mac.verify_slice(&given).map_err(|_| ())
}

/// The files of one vault in a sync folder, as they are. Nothing is checked yet.
pub struct FolderContents {
    dir: PathBuf,
    vault: Option<VaultFile>,
    devices: Vec<(Tag, DeviceFile)>,
    items: Vec<(ItemId, Envelope)>,
    bad: Bad,
    ignored_files: usize,
}

/// Files that can't be used. One of them must not stop everything else, and must never pass for
/// a deletion.
#[derive(Default)]
struct Bad {
    /// Cut short, merged by Git, or not signed by someone who can open the vault.
    items: BTreeSet<ItemId>,
    devices: BTreeSet<Tag>,
    /// The disk or the drive's program didn't hand them out. They may well be good and hold
    /// something new, so they aren't written over.
    unread_items: BTreeSet<ItemId>,
    unread_devices: BTreeSet<Tag>,
}

impl FolderContents {
    fn empty(dir: PathBuf) -> Self {
        Self {
            dir,
            vault: None,
            devices: Vec::new(),
            items: Vec::new(),
            bad: Bad::default(),
            ignored_files: 0,
        }
    }

    /// Sort one file in. `bytes` is `None` if it is there but wasn't handed out.
    fn add(&mut self, kind: Kind, stem: Option<&str>, bytes: Option<&[u8]>) {
        match kind {
            Kind::Device => match stem.and_then(|s| from_hex(s).ok()) {
                Some(id) => match bytes.map(parse) {
                    None => _ = self.bad.unread_devices.insert(id),
                    Some(Ok(file)) => self.devices.push((id, file)),
                    Some(Err(_)) => _ = self.bad.devices.insert(id),
                },
                None => self.ignored_files += 1,
            },
            Kind::Item => match stem.and_then(|s| s.parse().ok()) {
                Some(id) => match bytes.map(parse) {
                    None => _ = self.bad.unread_items.insert(id),
                    Some(Ok(envelope)) => self.items.push((id, envelope)),
                    Some(Err(_)) => _ = self.bad.items.insert(id),
                },
                None => self.ignored_files += 1,
            },
        }
    }

    /// The same as [`read_folder`], for a folder that isn't on this computer. `files` are the
    /// names inside the vault's folder, such as `items/<id>.json`, with what is in them, or `None`
    /// for one that is there but couldn't be read.
    ///
    /// Leave no file out: a missing one counts as never written, and is written again.
    ///
    /// # Errors
    /// [`SyncError::UnsupportedFormat`] or [`SyncError::TooBig`].
    pub fn from_files<'a>(
        files: impl IntoIterator<Item = (&'a str, Option<&'a [u8]>)>,
    ) -> Result<Self, SyncError> {
        let mut found = Self::empty(PathBuf::new());
        let mut size = 0u64;
        for (name, bytes) in files {
            size = size.saturating_add(bytes.map_or(0, |b| b.len() as u64));
            if size > MAX_FOLDER_BYTES {
                return Err(SyncError::TooBig);
            }
            let bytes = bytes.map(|b| {
                if b.len() as u64 > MAX_FILE_BYTES {
                    &[]
                } else {
                    b
                }
            });
            let path = Path::new(name);
            if name == "vault.json" {
                let bytes = bytes.ok_or_else(|| std::io::Error::other("vault.json wasn't read"))?;
                found.vault = parse_vault_file(bytes)?;
            } else if name == "manifest.json" {
                let FormatOnly { format_version } = parse(bytes.unwrap_or_default())?;
                return Err(SyncError::UnsupportedFormat(format_version));
            } else if path.extension().is_some_and(|e| e == "json") {
                match name.split_once('/') {
                    Some(("devices", _)) => found.add(Kind::Device, stem(path), bytes),
                    Some(("items", _)) => found.add(Kind::Item, stem(path), bytes),
                    _ => found.ignored_files += 1,
                }
            }
        }
        Ok(found)
    }

    /// The vault these files belong to, as far as they say. Nothing is checked yet.
    #[must_use]
    pub fn vault_info(&self) -> Option<&VaultInfo> {
        self.vault
            .as_ref()
            .filter(|f| f.info.id == f.header.vault_id)
            .map(|f| &f.info)
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Device,
    Item,
}

/// Read what `folder` holds for a vault. Only touches the disk.
///
/// # Errors
/// [`SyncError::Io`], [`SyncError::UnsupportedFormat`] for a folder from another version of
/// Acorn, or [`SyncError::TooBig`]. Single files that can't be used are no error.
pub fn read_folder(folder: &Path, vault_id: VaultId) -> Result<FolderContents, SyncError> {
    let dir = std::fs::canonicalize(folder)?.join(vault_id.to_string());
    let mut found = FolderContents::empty(dir);
    if !is_folder(&found.dir)? {
        return Ok(found);
    }
    // Formats 1 and 2 had this file.
    let old = found.dir.join("manifest.json");
    if old.symlink_metadata().is_ok() {
        let FormatOnly { format_version } = parse(&read_file(&old)?)?;
        return Err(SyncError::UnsupportedFormat(format_version));
    }
    found.vault = read_vault_file(&found.dir)?;

    let mut size = 0;
    for (kind, name) in [(Kind::Device, "devices"), (Kind::Item, "items")] {
        for path in json_files(&found.dir.join(name))? {
            let bytes = read_counted(&path, &mut size)?;
            found.add(kind, stem(&path), bytes.as_deref());
        }
    }
    Ok(found)
}

/// `None` if there is none or it is rubbish. It can be written again from any device.
fn read_vault_file(dir: &Path) -> Result<Option<VaultFile>, SyncError> {
    let path = dir.join("vault.json");
    if path.symlink_metadata().is_err() {
        return Ok(None);
    }
    let bytes = match read_file(&path) {
        Err(SyncError::CorruptEnvelope) => return Ok(None),
        other => other?,
    };
    parse_vault_file(&bytes)
}

fn parse_vault_file(bytes: &[u8]) -> Result<Option<VaultFile>, SyncError> {
    if let Ok(FormatOnly { format_version }) = parse(bytes)
        && format_version != FORMAT_VERSION
    {
        return Err(SyncError::UnsupportedFormat(format_version));
    }
    Ok(parse(bytes).ok())
}

/// [`FolderContents`] that someone who can open the vault has written.
struct Checked {
    dir: PathBuf,
    vault: Option<(VaultInfo, VaultHeader)>,
    devices: BTreeMap<Tag, u64>,
    abouts: BTreeMap<Tag, SealedItem>,
    items: BTreeMap<ItemId, Version>,
    bad: Bad,
    ignored_files: usize,
}

impl Checked {
    /// Nobody has synced this vault here yet.
    fn is_empty(&self) -> bool {
        let Bad {
            items,
            devices,
            unread_items,
            unread_devices,
        } = &self.bad;
        self.vault.is_none()
            && self.devices.is_empty()
            && self.items.is_empty()
            && items.is_empty()
            && devices.is_empty()
            && unread_items.is_empty()
            && unread_devices.is_empty()
    }
}

impl FolderContents {
    fn check(self, vault_id: VaultId, signer: &Signer<'_>) -> Result<Checked, SyncError> {
        // A bad one is left out and written again, so that it can't lock anybody out.
        let vault = self.vault.and_then(|f| {
            let mac = signer.vault(&f.info, &f.header).ok()?;
            let ours = f.info.id == vault_id && f.header.vault_id == vault_id;
            (ours && verify(mac, &f.mac_hex).is_ok()).then_some((f.info, f.header))
        });
        let mut bad = self.bad;
        let mut devices = BTreeMap::new();
        let mut abouts = BTreeMap::new();
        for (id, file) in self.devices {
            if file.format_version != FORMAT_VERSION {
                return Err(SyncError::UnsupportedFormat(file.format_version));
            }
            let mac = signer.device(vault_id, &id, file.sequence)?;
            if verify(mac, &file.mac_hex).is_ok() {
                devices.insert(id, file.sequence);
                abouts.extend(file.about.map(|a| (id, a)));
            } else {
                bad.devices.insert(id);
            }
        }
        let mut items = BTreeMap::new();
        for (id, envelope) in self.items {
            match signer.check_item(envelope) {
                Ok(v) if v.meta.vault_id == vault_id && v.meta.id == id => {
                    items.insert(id, v);
                }
                _ => _ = bad.items.insert(id),
            }
        }
        Ok(Checked {
            dir: self.dir,
            vault,
            devices,
            abouts,
            items,
            bad,
            ignored_files: self.ignored_files,
        })
    }
}

/// Files that a sync wants to write. The database already holds all of it, so losing this only
/// means that the next sync writes them.
#[must_use = "the folder is only written by `write`"]
pub struct Outgoing {
    vault_id: VaultId,
    dir: PathBuf,
    files: Vec<(PathBuf, Vec<u8>)>,
    own_device: Tag,
    devices: BTreeMap<Tag, u64>,
    gone: BTreeSet<Tag>,
    report: SyncReport,
}

impl Outgoing {
    /// What [`Outgoing::write`] would write, for a folder that isn't on this computer. Write them
    /// in this order: the last one says that the others are there.
    pub fn files(&self) -> impl Iterator<Item = (String, &[u8])> {
        self.files.iter().map(|(name, bytes)| {
            let name = name.to_string_lossy().replace('\\', "/");
            (name, bytes.as_slice())
        })
    }

    /// Write the files. Only touches the disk.
    ///
    /// # Errors
    /// [`SyncError::Io`], or [`SyncError::CorruptEnvelope`] if a folder was replaced by a link.
    pub fn write(&self) -> Result<(), SyncError> {
        if self.files.is_empty() {
            return Ok(());
        }
        for dir in [
            self.dir.clone(),
            self.dir.join("items"),
            self.dir.join("devices"),
        ] {
            if !is_folder(&dir)? {
                make_folder(&dir)?;
            }
        }
        for (name, bytes) in &self.files {
            write_file(&self.dir.join(name), bytes).map_err(|e| match e {
                SyncError::Io(e) => {
                    std::io::Error::new(e.kind(), format!("{}: {e}", name.display())).into()
                }
                e => e,
            })?;
        }
        Ok(())
    }

    /// Remember what was written. `written` is what [`Outgoing::write`] returned.
    ///
    /// # Errors
    /// The error in `written`, or [`SyncError::Store`]. But if a password or recovery key from
    /// another device applies here now, that counts more: it would never be said again.
    pub fn finish(
        self,
        store: &VaultStore,
        written: Result<(), SyncError>,
    ) -> Result<SyncReport, SyncError> {
        // What was received is here already, so whoever shows the vault has to read it again.
        let must_be_told = self.report.password_changed
            || self.report.recovery_changed
            || self.report.received > 0;
        let (report, done) = self.remember(store, written);
        match done {
            Err(e) if !must_be_told => Err(e),
            _ => Ok(report),
        }
    }

    /// [`Outgoing::finish`] after joining: the vault is here now, whether the folder could be
    /// written or not. [`SyncReport::not_written`] says which.
    #[must_use]
    pub fn finish_join(self, store: &VaultStore, written: Result<(), SyncError>) -> SyncReport {
        self.remember(store, written).0
    }

    fn remember(
        mut self,
        store: &VaultStore,
        written: Result<(), SyncError>,
    ) -> (SyncReport, Result<(), SyncError>) {
        let done = written.and_then(|()| {
            let (own, devices, gone) = (self.own_device, &self.devices, &self.gone);
            Ok(store.save_sync_devices(self.vault_id, own, devices, gone)?)
        });
        self.report.not_written = done.as_ref().err().map(ToString::to_string);
        (self.report, done)
    }
}

/// What the user has said yes to. Two questions, so one answer never counts for the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Accept {
    /// Use a folder that went back to an earlier state ([`SyncError::RollbackDetected`]).
    pub older: bool,
    /// Delete much of the vault here ([`SyncError::ManyDeletions`]).
    pub deletions: bool,
}

/// Check what was read from a folder and settle it with the vault. The result is stored here at
/// once, all or nothing; what has to go to the folder is returned.
///
/// Reload anything read from `store` afterwards, also if writing the folder fails.
///
/// # Errors
/// As [`sync_vault`]. Nothing is changed then.
pub fn merge_folder(
    store: &VaultStore,
    vault: &UnlockedVault,
    folder: FolderContents,
    accept: Accept,
) -> Result<Outgoing, SyncError> {
    let key = vault.sync_mac_key()?;
    let signer = Signer { key: &key };
    let folder = folder.check(vault.vault_id(), &signer)?;
    store.sync_transaction(vault.vault_id(), |here| {
        merge(vault, &signer, here, folder, accept)
    })
}

/// Sync `vault` with `folder`, in both directions.
///
/// Reload anything read from `store` afterwards. [`Accept`] says what the user has
/// agreed to. With `older`, newer items on this device are sent again.
///
/// # Errors
/// [`SyncError::RollbackDetected`] if the folder is older than last time,
/// [`SyncError::ManyDeletions`] if much of the vault would go, or a storage error.
/// Nothing is changed then. Files that weren't written by someone who can open this vault are
/// never used; the report names them.
pub fn sync_vault(
    store: &VaultStore,
    vault: &UnlockedVault,
    folder: &Path,
    accept: Accept,
) -> Result<SyncReport, SyncError> {
    let contents = read_folder(folder, vault.vault_id())?;
    let outgoing = merge_folder(store, vault, contents, accept)?;
    let written = outgoing.write();
    outgoing.finish(store, written)
}

fn merge(
    vault: &UnlockedVault,
    signer: &Signer<'_>,
    here: SyncSnapshot,
    folder: Checked,
    accept: Accept,
) -> Result<(SyncChanges, Outgoing), SyncError> {
    let vault_id = vault.vault_id();
    // Each file has one writer, so its number never goes back unless the file does. Nobody takes
    // a file away either, unless this is a new folder. If another device got further meanwhile,
    // the folder is alive and only a file is behind.
    let seen = |id: &Tag| here.devices.get(id).copied();
    let new_folder = folder.is_empty();
    let went_back = here
        .devices
        .iter()
        .filter(|(id, _)| {
            let Bad {
                devices,
                unread_devices,
                ..
            } = &folder.bad;
            !devices.contains(*id) && !unread_devices.contains(*id)
        })
        .find_map(|(id, seen)| match folder.devices.get(id) {
            Some(found) => (found < seen).then_some((*seen, *found)),
            None => (!new_folder && !here.gone.contains(id)).then_some((*seen, 0)),
        });
    let went_on = folder
        .devices
        .iter()
        .any(|(id, found)| seen(id).is_none_or(|seen| *found > seen));
    if let Some((expected_min, found)) = went_back
        && !went_on
        && !accept.older
    {
        return Err(SyncError::RollbackDetected {
            expected_min,
            found,
        });
    }

    let mut merge = Merge {
        vault,
        signer,
        changes: SyncChanges::default(),
        send: Vec::new(),
        copies: BTreeMap::new(),
        report: SyncReport {
            ignored_files: folder.ignored_files,
            ..SyncReport::default()
        },
    };
    let mut local = BTreeMap::new();
    for (item, known) in here.items {
        let version = merge.current(item, known)?;
        local.insert(version.meta.id, version);
    }
    let ids: BTreeSet<ItemId> = local.keys().chain(folder.items.keys()).copied().collect();
    let unread = &folder.bad.unread_items;
    for id in ids.difference(unread) {
        // Without a usable file, ours is written.
        merge.item(local.get(id), folder.items.get(id))?;
    }
    for (id, copy) in std::mem::take(&mut merge.copies) {
        // Made before, here or elsewhere. It may have been edited or deleted since.
        if !ids.contains(&id) {
            merge.report.conflicts += 1;
            merge.keep(&copy);
            if !unread.contains(&id) {
                merge.push(copy);
            }
        }
    }

    let live = local.values().filter(|v| !v.meta.deleted).count();
    let goes =
        |meta: &ItemMeta| meta.deleted && local.get(&meta.id).is_some_and(|v| !v.meta.deleted);
    let deleted = merge.changes.items.iter().filter(|(m, _)| goes(m)).count();
    if deleted >= MANY_DELETIONS && deleted * 2 >= live && !accept.deletions {
        return Err(SyncError::ManyDeletions { deleted, of: live });
    }

    let mut files = Vec::new();
    for id in folder.bad.items.iter().chain(unread) {
        let name = format!("items/{id}.json");
        if merge.send.iter().any(|v| v.meta.id == *id) {
            merge.report.repaired.push(name);
        } else {
            merge.report.damaged.push(name);
        }
    }
    for v in &merge.send {
        files.push((
            Path::new("items").join(format!("{}.json", v.meta.id)),
            json(&signer.envelope(v)?)?,
        ));
    }

    let mut header = here.header.clone();
    if let Some((_, theirs)) = &folder.vault {
        header = here.header.merged(theirs)?;
        merge.report.password_changed = header.password_slot != here.header.password_slot;
        merge.report.recovery_changed = header.recovery_slot != here.header.recovery_slot;
    }
    if header != here.header {
        merge.changes.header = Some(header.clone());
    }
    header.keychain_slot = None; // belongs to this device only
    if folder.vault.is_none_or(|(_, theirs)| theirs != header) {
        let file = VaultFile {
            format_version: FORMAT_VERSION,
            mac_hex: finish(signer.vault(&here.info, &header)?),
            info: here.info,
            header,
        };
        files.push(("vault.json".into(), json(&file)?));
    }

    // Somebody else wrote under our name: this database was copied, or it is an older one that
    // was put back. Two devices must not share a name.
    let known = here
        .own_device
        .and_then(|id| Some((id, *here.devices.get(&id)?)));
    let (own_device, last) = match known {
        Some((id, last)) if folder.devices.get(&id).is_none_or(|n| *n <= last) => (id, last),
        _ => (random_tag()?, 0),
    };
    let mut devices = folder.devices;
    let mut abouts: BTreeMap<Tag, About> = devices
        .iter()
        .filter_map(|(id, n)| Some((*id, About::open(vault, id, *n, folder.abouts.get(id))?)))
        .collect();
    let name = core_platform::computer_name();
    let renamed = name.is_some() && abouts.get(&own_device).map(|a| a.name.as_str()) != name;
    let mut sequence = last;
    if !files.is_empty() || devices.get(&own_device) != Some(&last) || renamed {
        sequence = last.saturating_add(1);
        let about = About {
            name: name.unwrap_or_default().to_owned(),
            wrote_at: Timestamp::now(),
        };
        let file = DeviceFile {
            format_version: FORMAT_VERSION,
            sequence,
            about: Some(vault.seal_device(&own_device, sequence, &json(&about)?)?),
            mac_hex: finish(signer.device(vault_id, &own_device, sequence)?),
        };
        // Last: it says that the others are there.
        files.push((
            Path::new("devices").join(format!("{}.json", to_hex(&own_device))),
            json(&file)?,
        ));
        devices.insert(own_device, sequence);
        abouts.insert(own_device, about);
    }
    merge.report.computers = computers(&devices, abouts, &own_device);
    // What the next sync compares with. Going back takes the user's yes.
    let mut gone = BTreeSet::new();
    for (id, seen) in &here.devices {
        if *id == own_device {
            continue;
        }
        match devices.entry(*id) {
            Entry::Occupied(mut found) if !accept.older => {
                let most = (*found.get()).max(*seen);
                found.insert(most);
            }
            Entry::Occupied(_) => {}
            Entry::Vacant(missing) => {
                missing.insert(*seen);
                if new_folder || accept.older || here.gone.contains(id) {
                    gone.insert(*id);
                }
            }
        }
    }
    for id in folder.bad.devices.iter().chain(&folder.bad.unread_devices) {
        let name = format!("devices/{}.json", to_hex(id));
        if *id == own_device {
            merge.report.repaired.push(name);
        } else {
            merge.report.damaged.push(name);
        }
    }
    merge.report.ignored_files += merge.report.damaged.len();
    merge.report.sequence = sequence;

    Ok((
        merge.changes,
        Outgoing {
            vault_id,
            dir: folder.dir,
            files,
            own_device,
            devices,
            gone,
            report: merge.report,
        },
    ))
}

fn computers(
    devices: &BTreeMap<Tag, u64>,
    mut abouts: BTreeMap<Tag, About>,
    own: &Tag,
) -> Vec<SyncComputer> {
    let mut all: Vec<_> = devices
        .keys()
        .map(|id| {
            let about = abouts.remove(id);
            SyncComputer {
                wrote_at: about.as_ref().map(|a| a.wrote_at),
                name: about.map(|a| a.name).filter(|n| !n.is_empty()),
                is_this: id == own,
            }
        })
        .collect();
    all.sort_by_key(|c| std::cmp::Reverse((c.is_this, c.wrote_at)));
    all
}

struct Merge<'a> {
    vault: &'a UnlockedVault,
    signer: &'a Signer<'a>,
    changes: SyncChanges,
    send: Vec<Version>,
    copies: BTreeMap<ItemId, Version>,
    report: SyncReport,
}

impl Merge<'_> {
    /// The version of a stored item. One that was changed since the last sync is a new one.
    fn current(
        &mut self,
        (meta, sealed): StoredItem,
        known: Option<ItemVersion>,
    ) -> Result<Version, SyncError> {
        let content = self.signer.content(&meta, sealed.as_ref())?;
        let is = match known {
            Some(known) if known.content == content => known,
            before => {
                let mut replaces = BTreeSet::new();
                if let Some(before) = before {
                    replaces = before.replaces;
                    replaces.insert(before.id);
                }
                let is = ItemVersion {
                    content,
                    id: content,
                    origin: content,
                    replaces,
                };
                self.changes.versions.push((meta.id, is.clone()));
                is
            }
        };
        Ok(Version { meta, sealed, is })
    }

    fn item(&mut self, local: Option<&Version>, remote: Option<&Version>) -> Result<(), SyncError> {
        match (local, remote) {
            (None, None) => {}
            (Some(l), None) => self.push(l.clone()),
            (None, Some(r)) => self.pull(r)?,
            (Some(l), Some(r)) if l.is.id == r.is.id => {
                if l.is.replaces != r.is.replaces {
                    let mut both = l.clone();
                    both.is.replaces.extend(&r.is.replaces);
                    if both.is.replaces != l.is.replaces {
                        self.changes.versions.push((l.meta.id, both.is.clone()));
                    }
                    if both.is.replaces != r.is.replaces {
                        self.push(both);
                    }
                }
            }
            (Some(l), Some(r)) if l.is.replaces.contains(&r.is.id) => self.push(l.clone()),
            (Some(l), Some(r)) if r.is.replaces.contains(&l.is.id) => self.pull(r)?,
            (Some(l), Some(r)) => self.settle(l, r)?,
        }
        Ok(())
    }

    fn push(&mut self, v: Version) {
        self.report.sent += 1;
        self.send.push(v);
    }

    fn keep(&mut self, v: &Version) {
        self.changes.items.push(v.stored());
        self.changes.versions.push((v.meta.id, v.is.clone()));
    }

    fn pull(&mut self, v: &Version) -> Result<(), SyncError> {
        if let Some(sealed) = &v.sealed {
            self.vault.open(&v.meta, sealed)?;
        }
        self.report.received += 1;
        self.keep(v);
        Ok(())
    }

    /// Two versions that don't know of each other. Uses nothing but the two, so that every device
    /// comes to the same result.
    fn settle(&mut self, l: &Version, r: &Version) -> Result<(), SyncError> {
        // Whoever has seen the other's content decided against it.
        let seen = |by: &Version, v: &Version| by.is.replaces.contains(&v.is.origin);
        let order = |v: &Version, other: &Version| {
            (
                seen(v, other) && !seen(other, v),
                !v.meta.deleted,
                v.meta.updated_at,
                v.is.origin,
                v.is.id,
            )
        };
        let (winner, loser) = if order(l, r) >= order(r, l) {
            (l, r)
        } else {
            (r, l)
        };

        let mut meta = winner.meta;
        meta.revision = l.meta.revision.max(r.meta.revision).saturating_add(1);
        let payload = self.open(winner)?;
        if let Some(payload) = &payload
            && !seen(winner, loser)
            && let Some(other) = self.open(loser)?
            && !same_content(&other, payload)?
        {
            self.copy(loser, other)?;
        }

        let sealed = payload.map(|p| self.vault.seal(&meta, &p)).transpose()?;
        let (low, high) = if l.is.id < r.is.id { (l, r) } else { (r, l) };
        let mut replaces = l.is.replaces.clone();
        replaces.extend(&r.is.replaces);
        replaces.extend([l.is.id, r.is.id]);
        let version = Version {
            is: ItemVersion {
                content: self.signer.content(&meta, sealed.as_ref())?,
                id: self.signer.tag(MERGE_PREFIX, &[&low.is.id, &high.is.id])?,
                origin: winner.is.origin,
                replaces,
            },
            meta,
            sealed,
        };
        self.keep(&version);
        self.push(version);
        Ok(())
    }

    fn open(&self, v: &Version) -> Result<Option<ItemPayload>, SyncError> {
        let open = |s| self.vault.open(&v.meta, s);
        Ok(v.sealed.as_ref().map(open).transpose()?)
    }

    /// Put what lost next to the winner. The id comes from the content's first version, so
    /// however often and wherever this happens, there is one copy.
    fn copy(&mut self, loser: &Version, payload: ItemPayload) -> Result<(), SyncError> {
        // Trusted host keys have no name and are never edited.
        let Some(payload) = relabelled(payload, "other device") else {
            return Ok(());
        };
        let tag = self
            .signer
            .tag(COPY_PREFIX, &[loser.meta.id.as_bytes(), &loser.is.origin])?;
        let mut id = tag;
        id[6] = 0x70 | (id[6] & 0x0f); // the marks of a UUIDv7
        id[8] = 0x80 | (id[8] & 0x3f);
        let meta = ItemMeta {
            id: ItemId::from_bytes(id)?,
            revision: 1,
            ..loser.meta
        };
        let sealed = Some(self.vault.seal(&meta, &payload)?);
        let is = ItemVersion {
            content: self.signer.content(&meta, sealed.as_ref())?,
            id: tag,
            origin: tag,
            replaces: BTreeSet::new(),
        };
        self.copies.insert(meta.id, Version { meta, sealed, is });
        Ok(())
    }
}

/// Vaults that can be opened from `folder` with their master password.
///
/// # Errors
/// [`SyncError::Io`] if the folder can't be read. Folders that hold no vault are skipped.
pub fn vaults_in_folder(folder: &Path) -> Result<Vec<VaultInfo>, SyncError> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        if let Ok(Some(file)) = read_vault_file(&entry?.path())
            && file.info.id == file.header.vault_id
        {
            found.push(file.info);
        }
    }
    Ok(found)
}

/// Open a vault from a sync folder on a device that doesn't have it yet. A folder that can only be
/// read is enough; [`SyncReport::not_written`] says so.
///
/// # Errors
/// [`SyncError::Vault`] if the password is wrong. Nothing is stored after any error.
pub fn join_vault(
    store: &VaultStore,
    folder: &Path,
    vault_id: VaultId,
    password: &SecretString,
) -> Result<(VaultInfo, UnlockedVault, SyncReport), SyncError> {
    join(store, folder, vault_id, password, Outgoing::write)
}

fn join(
    store: &VaultStore,
    folder: &Path,
    vault_id: VaultId,
    password: &SecretString,
    write: impl FnOnce(&Outgoing) -> Result<(), SyncError>,
) -> Result<(VaultInfo, UnlockedVault, SyncReport), SyncError> {
    let contents = read_folder(folder, vault_id)?;
    let (info, unlocked, outgoing) = join_contents(store, contents, vault_id, password)?;
    // From here on the vault is here, and an error would say it isn't.
    let written = write(&outgoing);
    let report = outgoing.finish_join(store, written);
    Ok((info, unlocked, report))
}

/// [`join_vault`] for a folder that isn't on this computer. After this the vault is stored here;
/// write the files and call [`Outgoing::finish_join`].
///
/// # Errors
/// As [`join_vault`].
pub fn join_contents(
    store: &VaultStore,
    contents: FolderContents,
    vault_id: VaultId,
    password: &SecretString,
) -> Result<(VaultInfo, UnlockedVault, Outgoing), SyncError> {
    let file = contents.vault.as_ref().ok_or(SyncError::CorruptEnvelope)?;
    if file.info.id != vault_id || file.header.vault_id != vault_id {
        return Err(SyncError::VaultMismatch);
    }
    // Nothing here is signed yet for us: that needs the key, and the key needs this work first.
    let kdf = &file.header.kdf;
    if kdf.m_kib > MAX_JOIN_M_KIB || kdf.t_cost > MAX_JOIN_T_COST {
        return Err(SyncError::TooMuchWork);
    }
    let unlocked = unlock_with_password(&file.header, password)?;
    // Check the folder before keeping anything from it.
    let key = unlocked.sync_mac_key()?;
    let signer = Signer { key: &key };
    let contents = contents.check(vault_id, &signer)?;
    let Some((info, mut header)) = contents.vault.clone() else {
        return Err(SyncError::DeviceAuthFailed);
    };
    header.keychain_slot = None;

    let outgoing = store.join_transaction(&info, &header, |here| {
        merge(&unlocked, &signer, here, contents, Accept::default())
    })?;
    Ok((info, unlocked, outgoing))
}

/// Whether `path` is a real folder. A link could lead anywhere, and whoever can write to the
/// sync folder can put one there.
fn is_folder(path: &Path) -> Result<bool, SyncError> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(SyncError::CorruptEnvelope),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Files that end in `.json`. Others are still being written.
fn json_files(dir: &Path) -> Result<Vec<PathBuf>, SyncError> {
    if !is_folder(dir)? {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    let mut looked_at = 0;
    for entry in std::fs::read_dir(dir)? {
        looked_at += 1;
        if looked_at > MAX_FILES {
            return Err(SyncError::TooBig);
        }
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "json") {
            files.push(path);
        }
    }
    Ok(files)
}

fn stem(path: &Path) -> Option<&str> {
    path.file_stem()?.to_str()
}

/// Read a regular file that isn't too big, whatever it says about its size.
fn read_file(path: &Path) -> Result<Vec<u8>, SyncError> {
    // Before opening it: opening a pipe waits for somebody to write.
    if !path.symlink_metadata()?.is_file() {
        return Err(SyncError::CorruptEnvelope);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(SyncError::CorruptEnvelope);
    }
    Ok(bytes)
}

/// `None` if the disk doesn't hand it out, or it vanished just now. Nothing in it if it is no file
/// of ours: a link, or far too big.
fn read_counted(path: &Path, total: &mut u64) -> Result<Option<Vec<u8>>, SyncError> {
    let bytes = match read_file(path) {
        Ok(bytes) => bytes,
        Err(SyncError::Io(_)) => return Ok(None),
        // What was read before it turned out to be too big counts all the same.
        Err(_) => {
            *total += path
                .symlink_metadata()
                .map_or(0, |m| m.len().min(MAX_FILE_BYTES));
            Vec::new()
        }
    };
    *total += bytes.len() as u64;
    if *total > MAX_FOLDER_BYTES {
        return Err(SyncError::TooBig);
    }
    Ok(Some(bytes))
}

/// For the user alone, like the vault itself: whoever reads the wrapped key can guess passwords.
fn make_folder(dir: &Path) -> std::io::Result<()> {
    let mut new = std::fs::DirBuilder::new();
    new.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut new, 0o700);
    new.create(dir)
}

/// Replace a file at once, so that nobody ever sees half of it.
fn write_file(path: &Path, bytes: &[u8]) -> Result<(), SyncError> {
    // A new name every time, and only if nothing is there: a planted link is never followed.
    let part = path.with_extension(format!("{}.tmp", to_hex(&random_tag()?)));
    let mut new = OpenOptions::new();
    new.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
    let written = new
        .open(&part)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&part, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    Ok(written?)
}

fn parse<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, SyncError> {
    serde_json::from_slice(bytes).map_err(|_| SyncError::CorruptEnvelope)
}

fn json<T: Serialize>(value: &T) -> Result<Vec<u8>, SyncError> {
    serde_json::to_vec(value).map_err(|_| SyncError::CorruptEnvelope)
}

fn random_tag() -> Result<Tag, SyncError> {
    let mut tag = [0; 16];
    getrandom::fill(&mut tag).map_err(|_| SyncError::Crypto)?;
    Ok(tag)
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex<const N: usize>(s: &str) -> Result<[u8; N], SyncError> {
    if s.len() != 2 * N || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(SyncError::CorruptEnvelope);
    }
    let mut out = [0; N];
    for (byte, digits) in out.iter_mut().zip(s.as_bytes().chunks(2)) {
        let digits = std::str::from_utf8(digits).map_err(|_| SyncError::CorruptEnvelope)?;
        *byte = u8::from_str_radix(digits, 16).map_err(|_| SyncError::CorruptEnvelope)?;
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use core_domain::{Label, Timestamp};
    use core_vault::{KdfParams, create_vault};

    use super::*;

    /// The expected values come from Python's `hmac`: a folder written by one version of Acorn has to
    /// be readable by every other one.
    #[test]
    fn signatures_never_change() {
        let signer = Signer { key: &[7; 32] };
        let tag = signer.tag(VERSION_PREFIX, &[b"a", b"bc"]).unwrap();
        assert_eq!(to_hex(&tag), "9ad49bf3e0b71ec12578c7859e562377");

        let mut mac = signer.mac(DEVICE_PREFIX).unwrap();
        mac.update(&[0; 16]);
        mac.update(&[1; 16]);
        mac.update(&5u64.to_be_bytes());
        let hex = "af024ac57bfdefcbc86e9fb915ed78deb1ee8a53c1357c1c760bc13df18c72e9";
        assert_eq!(finish(mac.clone()), hex);
        assert!(verify(mac.clone(), hex).is_ok());
        assert!(verify(mac, &hex.replace("af02", "af03")).is_err());
    }

    /// Each was read up to its limit for nothing, and counted as nothing.
    #[test]
    fn files_that_are_too_big_count_too() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.json");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(MAX_FILE_BYTES + 1).unwrap();
        let mut total = 0;
        assert!(read_counted(&path, &mut total).unwrap().unwrap().is_empty());
        assert_eq!(total, MAX_FILE_BYTES);
        total = MAX_FOLDER_BYTES;
        assert!(matches!(
            read_counted(&path, &mut total),
            Err(SyncError::TooBig)
        ));
    }

    /// A folder on a server gives the same result as one on the disk.
    #[test]
    fn files_from_elsewhere_are_read_like_a_folder() {
        let password = SecretString::from("correct horse battery");
        let id = VaultId::new();
        let (header, vault, _) = create_vault(id, &password, KdfParams::owasp_floor()).unwrap();
        let info = VaultInfo {
            id,
            name: Label::new("Personal").unwrap(),
            created_at: Timestamp::now(),
        };
        let first = VaultStore::open_in_memory().unwrap();
        first.create_vault(&info, &header).unwrap();
        let none = FolderContents::from_files([]).unwrap();
        let out = merge_folder(&first, &vault, none, Accept::default()).unwrap();
        let mut files: Vec<_> = out.files().map(|(n, b)| (n, b.to_vec())).collect();
        assert!(files.last().unwrap().0.starts_with("devices/"));
        out.finish(&first, Ok(())).unwrap();

        files.push(("items/copy (conflict).json".into(), b"{}".to_vec()));
        let given = || files.iter().map(|(n, b)| (n.as_str(), Some(b.as_slice())));
        let contents = FolderContents::from_files(given()).unwrap();
        assert_eq!(contents.vault_info().unwrap().id, id);
        let second = VaultStore::open_in_memory().unwrap();
        let (joined, _, out) = join_contents(&second, contents, id, &password).unwrap();
        assert_eq!(joined.id, id);
        let report = out.finish_join(&second, Ok(()));
        assert_eq!((report.ignored_files, report.not_written), (1, None));

        // A vault file that couldn't be read must not pass for a new, empty folder.
        assert!(FolderContents::from_files([("vault.json", None)]).is_err());
        let old =
            FolderContents::from_files([("manifest.json", Some(&b"{\"format_version\":2}"[..]))]);
        assert!(matches!(old, Err(SyncError::UnsupportedFormat(2))));
    }

    /// Review R18: a folder that can't be written blocked every later try.
    #[test]
    fn joining_from_a_folder_that_can_only_be_read_works() {
        let dir = tempfile::tempdir().unwrap();
        let password = SecretString::from("correct horse battery");
        let first = VaultStore::open_in_memory().unwrap();
        let id = VaultId::new();
        let (header, vault, _) = create_vault(id, &password, KdfParams::owasp_floor()).unwrap();
        let info = VaultInfo {
            id,
            name: Label::new("Personal").unwrap(),
            created_at: Timestamp::now(),
        };
        first.create_vault(&info, &header).unwrap();
        sync_vault(&first, &vault, dir.path(), Accept::default()).unwrap();

        let store = VaultStore::open_in_memory().unwrap();
        let full = |_: &Outgoing| Err(std::io::Error::other("no space left").into());
        let (_, vault, report) = join(&store, dir.path(), id, &password, full).unwrap();
        assert!(report.not_written.unwrap().contains("no space left"));
        assert_eq!(store.list_vaults().unwrap().len(), 1);
        // The next sync does what is missing.
        sync_vault(&store, &vault, dir.path(), Accept::default()).unwrap();
        let devices = json_files(&dir.path().join(id.to_string()).join("devices")).unwrap();
        assert_eq!(devices.len(), 2);
    }

    #[test]
    fn computers_know_each_other_by_name_and_the_folder_doesnt() {
        let dir = tempfile::tempdir().unwrap();
        let password = SecretString::from("correct horse battery");
        let first = VaultStore::open_in_memory().unwrap();
        let id = VaultId::new();
        let (header, vault, _) = create_vault(id, &password, KdfParams::owasp_floor()).unwrap();
        let info = VaultInfo {
            id,
            name: Label::new("Personal").unwrap(),
            created_at: Timestamp::now(),
        };
        first.create_vault(&info, &header).unwrap();
        let sync = || sync_vault(&first, &vault, dir.path(), Accept::default()).unwrap();
        let alone = sync();
        let name = core_platform::computer_name().map(str::to_owned);
        assert_eq!(alone.computers.len(), 1);
        assert!(alone.computers[0].is_this && alone.computers[0].wrote_at.is_some());
        assert_eq!(alone.computers[0].name, name);
        assert_eq!(
            sync().sequence,
            alone.sequence,
            "nothing new, nothing written"
        );

        let second = VaultStore::open_in_memory().unwrap();
        join_vault(&second, dir.path(), id, &password).unwrap();
        let both = sync().computers;
        assert_eq!(both.iter().filter(|c| c.is_this).count(), 1);
        assert!(both[0].is_this && both[1].wrote_at.is_some());

        // What one says can't be put in the place of the other, and the sync goes on without it.
        let files = json_files(&dir.path().join(id.to_string()).join("devices")).unwrap();
        let read = |f: &PathBuf| -> DeviceFile {
            serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap()
        };
        let (a, b) = (read(&files[0]), read(&files[1]));
        for (file, own, other) in [(&files[0], &a, &b), (&files[1], &b, &a)] {
            let text = std::fs::read_to_string(file).unwrap();
            assert!(
                !name
                    .as_ref()
                    .is_some_and(|n| n.len() > 3 && text.contains(n))
            );
            let swapped = DeviceFile {
                about: other.about.clone(),
                mac_hex: own.mac_hex.clone(),
                ..*own
            };
            std::fs::write(file, json(&swapped).unwrap()).unwrap();
        }
        let after = sync();
        assert!(after.damaged.is_empty());
        let others: Vec<_> = after.computers.iter().filter(|c| !c.is_this).collect();
        assert_eq!(others.len(), 1);
        assert_eq!((&others[0].name, others[0].wrote_at), (&None, None));
    }
}
