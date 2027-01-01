//! Vault sync through a folder on the user's own server.
//!
//! Any server that takes SSH and allows SFTP will do. It holds the same files as a synced folder
//! (see [`core_sync::folder`]): encrypted and signed here, so the server can't read them, and can't
//! change one without being noticed.
//!
//! Looking for news is cheap. Every device writes its own small file last, so as long as those are
//! the same as before, nothing else is read. Every tenth look lists everything all the same: a
//! computer that lost its connection while writing may have left items without saying so.

use std::collections::{BTreeMap, BTreeSet};

use core_domain::{VaultId, VaultInfo};
use core_sftp::{EntryKind, RemoteEntry, SftpClient, SftpError};
use core_sync::{FolderContents, Outgoing, SyncError};
use futures_util::{StreamExt, stream};
use thiserror::Error;

/// Where the files go if the user names no other folder. Below the home folder there.
pub const DEFAULT_FOLDER: &str = "acorn-sync";
/// As in a local folder: no item comes close.
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_FOLDER_BYTES: u64 = 256 * 1024 * 1024;
/// A server can list any number of empty files, and each costs a question.
const MAX_FILES: usize = 100_000;
const MAX_DEVICES: usize = 1_000;
/// Files asked for at the same time. A far server would take seconds for hundreds one by one.
const AT_ONCE: usize = 16;
/// After so many short looks comes a full one.
const SHORT_LOOKS: u8 = 9;
/// More vaults than anyone has in one folder.
const MAX_VAULTS: usize = 64;

/// Why the folder on the server can't be used. Never holds secrets.
#[derive(Debug, Error)]
pub enum RemoteError {
    #[error(transparent)]
    Sftp(#[from] SftpError),
    #[error(transparent)]
    Sync(#[from] SyncError),
    #[error("choose a folder name on the server, without \"..\"")]
    BadFolder,
}

/// What one file looked like when it was read.
struct Seen {
    size: u64,
    modified: Option<u32>,
    bytes: Vec<u8>,
}

/// A vault's folder on a server, and what it held at the last look.
///
/// Keep it between two syncs. Without it everything is read again, which is slower but just as
/// right.
#[derive(Default)]
pub struct RemoteFolder {
    folder: String,
    vault: Option<VaultId>,
    files: BTreeMap<String, Seen>,
    /// The newest time on any file at the last look. A file changed after that look has this time
    /// or a later one.
    newest: u32,
    short_looks: u8,
    /// Files that were there at the last look but weren't handed out. While there are any, every
    /// look is a full one: left out, they would count as missing and be written over.
    unread: BTreeSet<String>,
}

impl RemoteFolder {
    /// `folder` as the user typed it. A relative one starts at the home folder there.
    ///
    /// # Errors
    /// [`RemoteError::BadFolder`] if it has `..` or control characters, or is `/` itself.
    pub fn new(folder: &str) -> Result<Self, RemoteError> {
        let folder = folder.trim();
        let folder = if folder.is_empty() {
            DEFAULT_FOLDER
        } else {
            folder
        };
        let folder = folder.strip_prefix("~/").unwrap_or(folder);
        let trimmed = folder.trim_end_matches('/');
        let bad = trimmed.is_empty()
            || trimmed == "~"
            || trimmed.chars().any(char::is_control)
            || trimmed.split('/').any(|part| part == "..");
        if bad {
            return Err(RemoteError::BadFolder);
        }
        Ok(Self {
            folder: trimmed.to_owned(),
            ..Self::default()
        })
    }

    fn dir(&self, vault: VaultId) -> String {
        format!("{}/{vault}", self.folder)
    }

    /// Vaults that can be opened from here with their master password.
    ///
    /// # Errors
    /// [`RemoteError::Sftp`] if the folder can't be read. A folder that isn't there holds none.
    pub async fn vaults(&self, sftp: &SftpClient) -> Result<Vec<VaultInfo>, RemoteError> {
        if !sftp.is_folder(&self.folder).await? {
            return Ok(Vec::new());
        }
        let mut found = Vec::new();
        let entries = sftp.list_dir(&self.folder).await?;
        let vaults = entries
            .iter()
            .filter(|e| e.kind == EntryKind::Directory && e.name.parse::<VaultId>().is_ok());
        for entry in vaults.take(MAX_VAULTS) {
            let path = format!("{}/vault.json", entry.path);
            let Ok(bytes) = sftp.read_small(&path, MAX_FILE_BYTES).await else {
                continue;
            };
            let contents = FolderContents::from_files([("vault.json", Some(bytes.as_slice()))]);
            if let Ok(contents) = contents
                && let Some(info) = contents.vault_info()
                && info.id.to_string() == entry.name
            {
                found.push(info.clone());
            }
        }
        Ok(found)
    }

    /// Read what the server holds for `vault`.
    ///
    /// # Errors
    /// [`RemoteError`]. A folder that can't be listed is an error and never counts as empty.
    pub async fn read(
        &mut self,
        sftp: &SftpClient,
        vault: VaultId,
    ) -> Result<FolderContents, RemoteError> {
        if self.vault != Some(vault) {
            self.forget();
            self.vault = Some(vault);
        }
        let dir = self.dir(vault);
        if !sftp.is_folder(&self.folder).await? || !sftp.is_folder(&dir).await? {
            self.forget();
            return Ok(FolderContents::from_files([])?);
        }
        let devices = list(sftp, &dir, "devices").await?;
        check_size(&devices, MAX_DEVICES)?;
        let fresh = fetch(sftp, &devices).await?;
        let same = !self.files.is_empty()
            && self.names("devices/").eq(fresh.keys().map(String::as_str))
            && fresh.iter().all(|(name, now)| {
                now.as_ref()
                    .is_some_and(|now| self.files.get(name).is_some_and(|s| s.bytes == now.bytes))
            });
        if same && self.unread.is_empty() && self.short_looks < SHORT_LOOKS {
            self.short_looks += 1;
            return self.contents();
        }

        self.short_looks = 0;
        let mut here = devices;
        here.extend(list(sftp, &dir, "items").await?);
        for (name, entry) in list(sftp, &dir, "").await? {
            if name == "vault.json" || name == "manifest.json" {
                here.insert(name, entry);
            }
        }
        check_size(&here, MAX_FILES)?;
        let wanted = here
            .iter()
            .filter(|(name, e)| !fresh.contains_key(*name) && !self.is_known(name, e))
            .map(|(name, e)| (name.clone(), e.clone()))
            .collect();
        let mut got = fetch(sftp, &wanted).await?;
        got.extend(fresh);

        self.files.retain(|name, _| here.contains_key(name));
        self.unread.clear();
        for (name, seen) in got {
            match seen {
                Some(seen) => _ = self.files.insert(name, seen),
                None => {
                    self.files.remove(&name);
                    self.unread.insert(name);
                }
            }
        }
        self.newest = here
            .values()
            .filter_map(|e| e.modified_at)
            .max()
            .unwrap_or(0);
        self.contents()
    }

    /// Write what a sync wants to send, in the order it asks for.
    ///
    /// # Errors
    /// [`RemoteError`]. The next sync does what is missing.
    pub async fn write(
        &mut self,
        sftp: &SftpClient,
        outgoing: &Outgoing,
        vault: VaultId,
    ) -> Result<(), RemoteError> {
        let files: Vec<_> = outgoing.files().collect();
        let Some((last, others)) = files.split_last() else {
            return Ok(());
        };
        let dir = self.dir(vault);
        self.make_folders(sftp, &dir).await?;
        // The next look reads the folder again. It knows what has not changed since.
        for (name, _) in &files {
            self.files.remove(name);
        }
        let others: Vec<_> = others
            .iter()
            .map(|(name, bytes)| (name.clone(), bytes.to_vec()))
            .collect();
        let mut sending = stream::iter(others)
            .map(|(name, bytes)| {
                let dir = dir.clone();
                async move { put(sftp, &dir, &name, &bytes).await }
            })
            .buffer_unordered(AT_ONCE);
        while let Some(done) = sending.next().await {
            done?;
        }
        drop(sending);
        put(sftp, &dir, &last.0, last.1).await
    }

    async fn make_folders(&self, sftp: &SftpClient, dir: &str) -> Result<(), RemoteError> {
        let mut path = String::new();
        // One by one, because a server makes no folders in between.
        for part in self.folder.split('/') {
            if !path.is_empty() || self.folder.starts_with('/') {
                path.push('/');
            }
            path.push_str(part);
            // Those above ours may be links or closed to us, as on a shared computer.
            if part.is_empty() || part == "." || path == self.folder {
                continue;
            }
            if sftp.canonicalize(&path).await.is_err() || sftp.version(&path).await.is_err() {
                sftp.make_private_folder(&path).await?;
            }
        }
        for path in [
            self.folder.clone(),
            dir.to_owned(),
            format!("{dir}/items"),
            format!("{dir}/devices"),
        ] {
            if !sftp.is_folder(&path).await?
                && let Err(e) = sftp.make_private_folder(&path).await
                // Another device may have been faster.
                && !sftp.is_folder(&path).await?
            {
                return Err(e.into());
            }
        }
        Ok(())
    }

    fn forget(&mut self) {
        self.files.clear();
        self.unread.clear();
        self.newest = 0;
    }

    fn names<'a>(&'a self, start: &'a str) -> impl Iterator<Item = &'a str> {
        self.files
            .keys()
            .map(String::as_str)
            .filter(move |n| n.starts_with(start))
    }

    /// Whether a file is surely the one read before. Times count in seconds, so one as new as the
    /// newest at that look may have been written again just after it.
    fn is_known(&self, name: &str, now: &RemoteEntry) -> bool {
        self.files.get(name).is_some_and(|seen| {
            seen.size == now.size
                && seen.modified == now.modified_at
                && now.modified_at.is_some_and(|t| t < self.newest)
        })
    }

    fn contents(&self) -> Result<FolderContents, RemoteError> {
        let read = self
            .files
            .iter()
            .map(|(name, seen)| (name.as_str(), Some(seen.bytes.as_slice())));
        let not = self.unread.iter().map(|name| (name.as_str(), None));
        Ok(FolderContents::from_files(read.chain(not))?)
    }
}

/// Refuse a folder that no vault fills, before anything in it is read.
fn check_size(files: &BTreeMap<String, RemoteEntry>, most: usize) -> Result<(), RemoteError> {
    let bytes = files.values().map(|e| e.size);
    if files.len() > most || bytes.fold(0, u64::saturating_add) > MAX_FOLDER_BYTES {
        return Err(SyncError::TooBig.into());
    }
    Ok(())
}

/// The regular files in `dir/sub` that a finished write leaves, by their name below `dir`.
async fn list(
    sftp: &SftpClient,
    dir: &str,
    sub: &str,
) -> Result<BTreeMap<String, RemoteEntry>, RemoteError> {
    let (path, start) = if sub.is_empty() {
        (dir.to_owned(), String::new())
    } else {
        (format!("{dir}/{sub}"), format!("{sub}/"))
    };
    if !sftp.is_folder(&path).await? {
        return Ok(BTreeMap::new());
    }
    let entries = sftp.list_dir(&path).await?;
    Ok(entries
        .into_iter()
        .filter(|e| e.kind == EntryKind::File && e.name.ends_with(".json"))
        .map(|e| (format!("{start}{}", e.name), e))
        .collect())
}

/// `None` for a file that is there but wasn't handed out.
async fn fetch(
    sftp: &SftpClient,
    files: &BTreeMap<String, RemoteEntry>,
) -> Result<BTreeMap<String, Option<Seen>>, RemoteError> {
    let files: Vec<_> = files
        .iter()
        .map(|(name, entry)| (name.clone(), entry.clone()))
        .collect();
    let mut reading = stream::iter(files)
        .map(|(name, entry)| async move {
            // What was read counts, whatever the server says and whether or not it is of use.
            let (bytes, read) = match sftp.read_small(&entry.path, MAX_FILE_BYTES).await {
                Ok(bytes) => {
                    let read = bytes.len() as u64;
                    (Some(bytes), read)
                }
                // No file of ours. Kept as rubbish, so that it is reported.
                Err(SftpError::TooLarge) => (Some(Vec::new()), MAX_FILE_BYTES),
                Err(_) => (None, 0),
            };
            let seen = bytes.map(|bytes| Seen {
                size: entry.size,
                modified: entry.modified_at,
                bytes,
            });
            (name, seen, read)
        })
        .buffer_unordered(AT_ONCE);
    let mut found = BTreeMap::new();
    let mut size = 0u64;
    while let Some((name, seen, read)) = reading.next().await {
        size = size.saturating_add(read);
        if size > MAX_FOLDER_BYTES {
            return Err(SyncError::TooBig.into());
        }
        found.insert(name, seen);
    }
    Ok(found)
}

async fn put(sftp: &SftpClient, dir: &str, name: &str, bytes: &[u8]) -> Result<(), RemoteError> {
    let (folder, file) = match name.rsplit_once('/') {
        Some((sub, file)) => (format!("{dir}/{sub}"), file),
        None => (dir.to_owned(), name),
    };
    Ok(sftp.replace_small(&folder, file, bytes).await?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_stays_where_the_user_put_it() {
        let folder = |typed| RemoteFolder::new(typed).map(|f| f.folder);
        assert_eq!(folder("").unwrap(), "acorn-sync");
        assert_eq!(folder(" ~/backup/acorn/ ").unwrap(), "backup/acorn");
        assert_eq!(folder("/srv/acorn").unwrap(), "/srv/acorn");
        for bad in ["/", "~", "~/", "../other", "a/../../b", "a\nb"] {
            assert!(
                matches!(folder(bad), Err(RemoteError::BadFolder)),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_folder_with_far_too_many_files_is_refused() {
        let files = |n: usize, size| -> BTreeMap<_, _> {
            let entry = |i| RemoteEntry {
                name: format!("{i}.json"),
                path: String::new(),
                kind: EntryKind::File,
                size,
                permissions: 0,
                modified_at: None,
            };
            (0..n).map(|i| (i.to_string(), entry(i))).collect()
        };
        assert!(check_size(&files(3, 10), 3).is_ok());
        for (n, size) in [(4, 0), (2, MAX_FOLDER_BYTES), (2, u64::MAX)] {
            assert!(check_size(&files(n, size), 3).is_err(), "{n} of {size}");
        }
    }

    /// Two writes in one second look alike from outside.
    #[test]
    fn a_file_as_new_as_the_last_look_is_read_again() {
        let mut folder = RemoteFolder::new("x").unwrap();
        let seen = |modified| Seen {
            size: 3,
            modified,
            bytes: b"abc".to_vec(),
        };
        folder.files.insert("items/a.json".into(), seen(Some(9)));
        folder.files.insert("items/b.json".into(), seen(Some(10)));
        folder.files.insert("items/c.json".into(), seen(None));
        folder.newest = 10;
        let entry = |size, modified_at| RemoteEntry {
            name: String::new(),
            path: String::new(),
            kind: EntryKind::File,
            size,
            permissions: 0,
            modified_at,
        };
        assert!(folder.is_known("items/a.json", &entry(3, Some(9))));
        assert!(!folder.is_known("items/a.json", &entry(4, Some(9))));
        assert!(!folder.is_known("items/b.json", &entry(3, Some(10))));
        assert!(!folder.is_known("items/c.json", &entry(3, None)));
        assert!(!folder.is_known("items/d.json", &entry(3, Some(9))));
    }
}
