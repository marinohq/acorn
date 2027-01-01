//! SFTP file browser and bounded streaming transfer queue over [`core_ssh::Session`].
//!
//! Files are streamed in fixed 64 KiB chunks directly between disk and SFTP — never
//! buffered wholly in RAM.

mod metered;
mod queue;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod replace_tests;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use core_ssh::Session;
use russh_sftp::client::SftpSession;
use russh_sftp::client::fs::File;
use russh_sftp::protocol::{FileAttributes, OpenFlags, StatusCode};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use metered::{Allowance, Metered};
pub use queue::{TransferDirection, TransferJob, TransferQueue, TransferState};

/// A server can make up folders without end.
const MAX_ENTRIES: usize = if cfg!(test) { 1_000 } else { 1_000_000 };
const MAX_DEPTH: usize = 128;
/// What the listing of one folder may take on the line: about a million files.
const MAX_LISTING_BYTES: u64 = if cfg!(test) {
    1024 * 1024
} else {
    256 * 1024 * 1024
};

/// Fixed streaming chunk size (64 KiB) to keep memory usage strictly bounded.
pub const STREAM_CHUNK_SIZE: usize = 64 * 1024;

/// Errors returned by SFTP operations.
#[derive(Debug, Error)]
pub enum SftpError {
    #[error("ssh channel error: {0}")]
    Ssh(#[from] core_ssh::SshError),
    #[error("sftp protocol error: {0}")]
    Protocol(String),
    #[error("local io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("transfer cancelled")]
    Cancelled,
    /// The new content is on the server, but under another name.
    #[error(
        "the file could not be put in place: {reason}. The whole new content is on the server as {part}"
    )]
    LeftBeside { part: String, reason: String },
    /// Whether the last step was carried out can't be found out.
    #[error(
        "the server stopped answering while the new file was put in place. The new content is there, either under its own name or as {part}"
    )]
    Unanswered { part: String },
    /// More than the caller wanted, whatever size the server had named.
    #[error("the file is too large")]
    TooLarge,
    /// More than a server's folder may hold in one transfer.
    #[error("that folder has too many files or levels")]
    TooManyFiles,
    /// A file name that can't be used safely on the other side.
    #[error("unusable file name: {0:?}")]
    BadName(String),
}

/// Kind of remote filesystem entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Directory,
    Symlink,
    Other,
}

/// Metadata for a single remote directory entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteEntry {
    pub name: String,
    pub path: String,
    pub kind: EntryKind,
    pub size: u64,
    pub permissions: u32,
    pub modified_at: Option<u32>,
}

/// The library sends 16 writes before it waits for an answer, which holds uploads to a third of
/// what the line can carry at a 20 ms round trip. OpenSSH's `sftp` keeps 64 in flight; so do we.
fn transfer_config() -> russh_sftp::client::Config {
    russh_sftp::client::Config {
        max_concurrent_writes: 64,
        ..russh_sftp::client::Config::default()
    }
}

type ClientError = russh_sftp::client::error::Error;

fn protocol(e: ClientError) -> SftpError {
    SftpError::Protocol(e.to_string())
}

/// The server said no. After a timeout or a broken line it may still have done as it was told.
fn is_refusal(e: &ClientError) -> bool {
    matches!(e, ClientError::Status(_))
}

/// What is under a name on the server.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Found {
    Nothing,
    /// A file with the expected size.
    Whole,
    Other,
}

/// Authenticated SFTP client wrapping an active [`Session`].
pub struct SftpClient {
    inner: SftpSession,
    listing: Arc<Allowance>,
}

impl SftpClient {
    /// Open an SFTP subsystem on an existing [`Session`].
    ///
    /// # Errors
    /// Returns [`SftpError`] if the SFTP subsystem fails to initialize.
    pub async fn open(session: &Session) -> Result<Self, SftpError> {
        Self::over(session.open_sftp_stream().await?).await
    }

    async fn over<S>(stream: S) -> Result<Self, SftpError>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let listing = Arc::new(Allowance::default());
        let stream = Metered::new(stream, Arc::clone(&listing));
        let inner = SftpSession::new_with_config(stream, transfer_config())
            .await
            .map_err(protocol)?;
        Ok(Self { inner, listing })
    }

    /// Resolve a remote path to its canonical form.
    ///
    /// # Errors
    /// Returns [`SftpError::Protocol`] if the server cannot resolve the path.
    pub async fn canonicalize(&self, path: &str) -> Result<String, SftpError> {
        self.inner
            .canonicalize(path)
            .await
            .map_err(|e| SftpError::Protocol(e.to_string()))
    }

    /// List entries in a remote directory, sorted with directories first then alphabetically.
    ///
    /// Names that no file can have, such as `../x`, are left out: whoever puts one behind a
    /// folder of this computer would write somewhere else.
    ///
    /// # Errors
    /// Returns [`SftpError::Protocol`] if reading the directory fails, or if it never ends.
    pub async fn list_dir(&self, path: &str) -> Result<Vec<RemoteEntry>, SftpError> {
        let mut entries = self.list_as_sent(path).await?;
        entries.retain(|e| !e.name.is_empty() && !e.name.contains(['/', '\0']));
        Ok(entries)
    }

    /// With every name the server sent, for copies, which stop at a bad one.
    async fn list_as_sent(&self, path: &str) -> Result<Vec<RemoteEntry>, SftpError> {
        // The library reads to the end, whenever that comes.
        let _limit = self.listing.start(MAX_LISTING_BYTES);
        let dir = self
            .inner
            .read_dir(path)
            .await
            .map_err(|e| SftpError::Protocol(e.to_string()))?;
        let base = path.trim_end_matches('/');
        let mut entries = Vec::new();
        for entry in dir {
            let name = entry.file_name();
            if name == "." || name == ".." {
                continue;
            }
            let meta = entry.metadata();
            let kind = if meta.is_dir() {
                EntryKind::Directory
            } else if meta.is_symlink() {
                EntryKind::Symlink
            } else if meta.is_regular() {
                EntryKind::File
            } else {
                EntryKind::Other
            };
            let full_path = if base.is_empty() {
                format!("/{name}")
            } else {
                format!("{base}/{name}")
            };
            entries.push(RemoteEntry {
                name,
                path: full_path,
                kind,
                size: meta.size.unwrap_or(0),
                permissions: meta.permissions.unwrap_or(0),
                modified_at: meta.mtime,
            });
        }
        entries.sort_by(|a, b| {
            let a_dir = a.kind == EntryKind::Directory;
            let b_dir = b.kind == EntryKind::Directory;
            b_dir.cmp(&a_dir).then_with(|| a.name.cmp(&b.name))
        });
        Ok(entries)
    }

    /// Create a remote directory.
    ///
    /// # Errors
    /// Returns [`SftpError::Protocol`] if creation fails.
    pub async fn mkdir(&self, path: &str) -> Result<(), SftpError> {
        self.inner
            .create_dir(path)
            .await
            .map_err(|e| SftpError::Protocol(e.to_string()))
    }

    /// Rename or move a remote file or directory.
    ///
    /// # Errors
    /// Returns [`SftpError::Protocol`] if renaming fails.
    pub async fn rename(&self, from: &str, to: &str) -> Result<(), SftpError> {
        self.inner
            .rename(from, to)
            .await
            .map_err(|e| SftpError::Protocol(e.to_string()))
    }

    /// Remove a remote regular file.
    ///
    /// # Errors
    /// Returns [`SftpError::Protocol`] if removal fails.
    pub async fn remove_file(&self, path: &str) -> Result<(), SftpError> {
        self.inner
            .remove_file(path)
            .await
            .map_err(|e| SftpError::Protocol(e.to_string()))
    }

    /// Remove an empty remote directory.
    ///
    /// # Errors
    /// Returns [`SftpError::Protocol`] if removal fails.
    pub async fn remove_dir(&self, path: &str) -> Result<(), SftpError> {
        self.inner
            .remove_dir(path)
            .await
            .map_err(|e| SftpError::Protocol(e.to_string()))
    }

    /// Change POSIX permissions on a remote path.
    ///
    /// # Errors
    /// Returns [`SftpError::Protocol`] if `set_metadata` fails.
    pub async fn chmod(&self, path: &str, mode: u32) -> Result<(), SftpError> {
        let attrs = FileAttributes {
            permissions: Some(mode),
            ..FileAttributes::empty()
        };
        self.inner
            .set_metadata(path, attrs)
            .await
            .map_err(|e| SftpError::Protocol(e.to_string()))
    }

    /// Size and time of the last change, to notice that somebody else changed a file.
    ///
    /// # Errors
    /// Returns [`SftpError::Protocol`] if the server refuses or the file is gone.
    pub async fn version(&self, path: &str) -> Result<(u64, Option<u32>), SftpError> {
        let meta = self
            .inner
            .metadata(path)
            .await
            .map_err(|e| SftpError::Protocol(e.to_string()))?;
        Ok((meta.size.unwrap_or(0), meta.mtime))
    }

    /// Send a local file to `remote_path`.
    ///
    /// The server's file stays whole until the new one is: that one is written next to it and
    /// then takes its place, with the same permissions and owner. A link keeps pointing at the
    /// file, which is the one replaced. If the owner can't be kept, or the folder takes no new
    /// files, the file is overwritten in place instead, as any other program would.
    ///
    /// # Errors
    /// Returns [`SftpError::Cancelled`] if `cancel` becomes true, [`SftpError::LeftBeside`] if
    /// the new file could not take the old one's place, or IO/protocol errors.
    pub async fn upload_file<F>(
        &self,
        local_path: &Path,
        remote_path: &str,
        cancel: &AtomicBool,
        mut on_progress: F,
    ) -> Result<u64, SftpError>
    where
        F: FnMut(u64, Option<u64>),
    {
        let local = tokio::fs::File::open(local_path).await?;
        let local_meta = local.metadata().await?;
        drop(local);
        let total = Some(local_meta.len());
        let mut on_progress = |n| on_progress(n, total);

        let old = self.inner.metadata(remote_path).await.ok();
        let regular = old
            .as_ref()
            .is_none_or(|m| m.permissions.is_none() || m.is_regular());
        // The file a link leads to. Of a new file only the folder exists.
        let target = match &old {
            Some(_) => self.canonicalize(remote_path).await?,
            None => remote_path.to_owned(),
        };
        // A file that is private here stays private there.
        let mode = match &old {
            Some(m) => m.permissions.map(|p| p & 0o7777),
            None => private_mode(&local_meta),
        };
        if regular && old.is_some() {
            // Taking the place of a file needs no right to write to it. Ask for that right.
            let file = self
                .open_with_mode(&target, OpenFlags::WRITE, None)
                .await
                .map_err(protocol)?;
            drop(file);
        }
        let part = part_name(&target);
        let make = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
        let opened = if regular {
            self.open_with_mode(&part, make, mode.map(|m| m & 0o777))
                .await
                .map(Some)
        } else {
            Ok(None)
        };
        let sink = match opened {
            Ok(Some(sink)) => sink,
            Err(e) if !is_refusal(&e) => {
                let _ = self.remove_file(&part).await;
                return Err(protocol(e));
            }
            // A folder that takes no new files, or a device.
            Ok(None) | Err(_) => {
                return self
                    .overwrite(local_path, &target, cancel, &mut on_progress)
                    .await;
            }
        };

        let sent = async {
            let same_owner = self.take_after(&sink, old.as_ref(), mode).await;
            let sent = send(local_path, sink, cancel, &mut on_progress).await?;
            Ok::<_, SftpError>((sent, same_owner))
        }
        .await;
        let (sent, same_owner) = match sent {
            Ok(done) => done,
            Err(e) => {
                let _ = self.remove_file(&part).await;
                return Err(e);
            }
        };
        if !same_owner {
            // The part stays until the file is whole again.
            return match self
                .overwrite(local_path, &target, &AtomicBool::new(false), &mut |_| {})
                .await
            {
                Ok(_) => {
                    let _ = self.remove_file(&part).await;
                    Ok(sent)
                }
                Err(e) => Err(SftpError::LeftBeside {
                    part,
                    reason: e.to_string(),
                }),
            };
        }
        self.put_in_place(&part, &target, sent).await?;
        Ok(sent)
    }

    /// Whether `path` is a real folder. `false` only if nothing is there.
    ///
    /// # Errors
    /// [`SftpError::Protocol`] if something else has the name, a link included, or if the server
    /// doesn't say.
    pub async fn is_folder(&self, path: &str) -> Result<bool, SftpError> {
        match self.inner.symlink_metadata(path).await {
            Ok(meta) if meta.is_dir() => Ok(true),
            Ok(_) => Err(SftpError::Protocol(format!("{path} is not a folder"))),
            Err(ClientError::Status(s)) if s.status_code == StatusCode::NoSuchFile => Ok(false),
            Err(e) => Err(protocol(e)),
        }
    }

    /// Make a folder that only this user can open. The folder above it has to be there.
    ///
    /// # Errors
    /// [`SftpError::Protocol`] if the server refuses.
    pub async fn make_private_folder(&self, path: &str) -> Result<(), SftpError> {
        self.mkdir(path).await?;
        self.chmod(path, 0o700).await
    }

    /// Everything in a small file.
    ///
    /// # Errors
    /// [`SftpError::TooLarge`] for more than `max` bytes, whatever size the server names.
    pub async fn read_small(&self, path: &str, max: u64) -> Result<Vec<u8>, SftpError> {
        self.read_counted(path, max, &AtomicU64::new(0)).await
    }

    /// [`SftpClient::read_small`], which adds what came to `total`, also when it fails. A server
    /// could otherwise send a lot, and then an error.
    ///
    /// # Errors
    /// As [`SftpClient::read_small`].
    pub async fn read_counted(
        &self,
        path: &str,
        max: u64,
        total: &AtomicU64,
    ) -> Result<Vec<u8>, SftpError> {
        let file = self.inner.open(path).await.map_err(protocol)?;
        let mut bytes = Vec::new();
        let read = file
            .take(max.saturating_add(1))
            .read_to_end(&mut bytes)
            .await;
        total.fetch_add(bytes.len() as u64, Ordering::Relaxed);
        read?;
        if bytes.len() as u64 > max {
            return Err(SftpError::TooLarge);
        }
        Ok(bytes)
    }

    /// Put `bytes` at `folder/name`, at once: nobody ever sees half of it. Only this user can
    /// read the file.
    ///
    /// # Errors
    /// As [`SftpClient::put_new`] and [`SftpClient::upload_file`].
    pub async fn replace_small(
        &self,
        folder: &str,
        name: &str,
        bytes: &[u8],
    ) -> Result<(), SftpError> {
        let part = format!("{name}.{}.tmp", uuid::Uuid::now_v7().simple());
        let part = self.put_new(folder, &part, bytes).await?;
        let path = format!("{}/{name}", folder.trim_end_matches('/'));
        let done = self.put_in_place(&part, &path, bytes.len() as u64).await;
        if done.is_err() {
            // Unlike a user's file, this one can be made again at any time.
            let _ = self.remove_file(&part).await;
        }
        done
    }

    /// Put `bytes` into a new file in `folder` that only this user can read, and return its path.
    /// Nothing is ever replaced: a taken name gets a number, as in `notes (2).txt`.
    ///
    /// # Errors
    /// Returns [`SftpError::BadName`] for a name that isn't one plain file name, or
    /// [`SftpError::Protocol`] if the server doesn't take the file.
    pub async fn put_new(
        &self,
        folder: &str,
        name: &str,
        bytes: &[u8],
    ) -> Result<String, SftpError> {
        if !is_plain_name(name) || name.chars().any(char::is_control) {
            return Err(SftpError::BadName(name.to_owned()));
        }
        let folder = self.canonicalize(folder).await?;
        let make = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
        let mut n = 1;
        let (path, mut file) = loop {
            let path = format!("{}/{}", folder.trim_end_matches('/'), numbered(name, n));
            match self.open_with_mode(&path, make, Some(0o600)).await {
                Ok(file) => break (path, file),
                // Servers say no more than "failure" when the name is taken.
                Err(e) if is_refusal(&e) && n < MAX_SAME_NAME => {
                    if !self.is_there(&path).await {
                        return Err(protocol(e));
                    }
                    n += 1;
                }
                Err(e) => return Err(protocol(e)),
            }
        };
        let written = async {
            file.write_all(bytes).await?;
            file.flush().await?;
            file.shutdown().await
        }
        .await;
        if let Err(e) = written {
            let _ = self.remove_file(&path).await;
            return Err(e.into());
        }
        Ok(path)
    }

    /// Also true for a link that leads nowhere, which takes the name as well.
    async fn is_there(&self, path: &str) -> bool {
        self.inner.symlink_metadata(path).await.is_ok()
    }

    async fn open_with_mode(
        &self,
        path: &str,
        flags: OpenFlags,
        mode: Option<u32>,
    ) -> Result<File, ClientError> {
        let attrs = FileAttributes {
            permissions: mode,
            ..FileAttributes::empty()
        };
        self.inner
            .open_with_flags_and_attributes(path, flags, attrs)
            .await
    }

    /// Give a new file the permissions and the owner of the one it replaces. False if the owner
    /// is another one and stays that way.
    async fn take_after(
        &self,
        new: &File,
        old: Option<&FileAttributes>,
        mode: Option<u32>,
    ) -> bool {
        let Some(old) = old else { return true };
        let owner = |m: &FileAttributes| (m.uid, m.gid);
        let differs = |m: Result<FileAttributes, _>| m.is_ok_and(|m| owner(&m) != owner(old));
        let mut same = true;
        if old.uid.is_some() && differs(new.metadata().await) {
            let attrs = FileAttributes {
                uid: old.uid,
                gid: old.gid,
                ..FileAttributes::empty()
            };
            same = new.set_metadata(attrs).await.is_ok() && !differs(new.metadata().await);
        }
        if mode.is_some() {
            // Again, because the server's umask counted before, and a new owner clears some.
            let attrs = FileAttributes {
                permissions: mode,
                ..FileAttributes::empty()
            };
            let _ = new.set_metadata(attrs).await;
        }
        same
    }

    /// Write into an existing file, or a new one, directly.
    async fn overwrite(
        &self,
        local_path: &Path,
        target: &str,
        cancel: &AtomicBool,
        on_progress: &mut impl FnMut(u64),
    ) -> Result<u64, SftpError> {
        let flags = OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE;
        let sink = self
            .open_with_mode(target, flags, None)
            .await
            .map_err(protocol)?;
        send(local_path, sink, cancel, on_progress).await
    }

    /// Let the finished `part`, which has `size` bytes, take the place of `path`.
    ///
    /// Something is removed only after the server refused to rename. Without an answer it may have
    /// done it, and `path` could be the new file already.
    async fn put_in_place(&self, part: &str, path: &str, size: u64) -> Result<(), SftpError> {
        let e = match self.inner.posix_rename(part, path).await {
            Ok(true) => return Ok(()),
            Err(e) if !is_refusal(&e) => e,
            _ => match self.inner.rename(part, path).await {
                Ok(()) => return Ok(()),
                Err(e) => e,
            },
        };
        if !is_refusal(&e) || !matches!(self.look(part, size).await, Ok(Found::Whole)) {
            return self.find_out(part, path, size, &e).await;
        }
        // This server doesn't rename over a file, so the old one has to go first.
        let removed = match self.inner.remove_file(path).await {
            Ok(()) => true,
            Err(e) if is_refusal(&e) => false,
            Err(e) => match self.look(path, size).await {
                Ok(Found::Nothing) => true,
                _ => return self.find_out(part, path, size, &e).await,
            },
        };
        match self.inner.rename(part, path).await {
            Ok(()) => Ok(()),
            // The old file is still there, so the part isn't needed.
            Err(e) if is_refusal(&e) && !removed => {
                let _ = self.remove_file(part).await;
                Err(protocol(e))
            }
            Err(e) => self.find_out(part, path, size, &e).await,
        }
    }

    /// Whether `part` took the place of `path` in spite of the error `e`.
    async fn find_out(
        &self,
        part: &str,
        path: &str,
        size: u64,
        e: &ClientError,
    ) -> Result<(), SftpError> {
        match self.look(part, size).await {
            Ok(Found::Whole) => Err(SftpError::LeftBeside {
                part: part.to_owned(),
                reason: e.to_string(),
            }),
            Ok(Found::Nothing) => match self.look(path, size).await {
                Ok(Found::Whole) => Ok(()),
                Ok(_) => Err(SftpError::Protocol(e.to_string())),
                Err(_) => Err(SftpError::Unanswered {
                    part: part.to_owned(),
                }),
            },
            Ok(Found::Other) => Err(SftpError::Protocol(e.to_string())),
            Err(_) => Err(SftpError::Unanswered {
                part: part.to_owned(),
            }),
        }
    }

    /// Asks more than once, because a server that stalled may need a moment.
    async fn look(&self, path: &str, size: u64) -> Result<Found, ClientError> {
        let mut answer = self.inner.metadata(path).await;
        for _ in 0..2 {
            if matches!(answer, Err(ClientError::Timeout)) {
                answer = self.inner.metadata(path).await;
            }
        }
        match answer {
            Ok(m) if m.is_dir() || m.size.is_some_and(|s| s != size) => Ok(Found::Other),
            Ok(_) => Ok(Found::Whole),
            Err(ClientError::Status(s)) if s.status_code == StatusCode::NoSuchFile => {
                Ok(Found::Nothing)
            }
            Err(e) => Err(e),
        }
    }

    /// Fetch a remote file to `local_path`. A file that is already there stays whole until the
    /// new one is. What is private on the server is private here.
    ///
    /// # Errors
    /// Returns [`SftpError::Cancelled`] if `cancel` becomes true, or IO/protocol errors.
    pub async fn download_file<F>(
        &self,
        remote_path: &str,
        local_path: &Path,
        cancel: &AtomicBool,
        mut on_progress: F,
    ) -> Result<u64, SftpError>
    where
        F: FnMut(u64, Option<u64>),
    {
        let meta = self.inner.metadata(remote_path).await.map_err(protocol)?;
        let total = meta.size;
        let mut remote = self.inner.open(remote_path).await.map_err(protocol)?;

        // The file a link leads to is the one replaced.
        let target = tokio::fs::canonicalize(local_path)
            .await
            .unwrap_or_else(|_| local_path.to_path_buf());
        let old = tokio::fs::metadata(&target).await.ok();
        if old.as_ref().is_some_and(|m| !m.is_file()) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "something that isn't a file has this name",
            )
            .into());
        }
        let mut name = std::ffi::OsString::from(".");
        name.push(target.file_name().unwrap_or_default());
        name.push(format!(".{}.acorn-part", uuid::Uuid::now_v7().simple()));
        let part = target.with_file_name(name);

        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if meta.permissions.is_some_and(|p| p & 0o077 == 0) || old.is_some() {
            options.mode(0o600);
        }
        let mut local = options.open(&part).await?;
        let fetched = async {
            let mut buf = vec![0u8; STREAM_CHUNK_SIZE];
            let mut transferred = 0u64;
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err(SftpError::Cancelled);
                }
                let n = remote.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                local.write_all(&buf[..n]).await?;
                transferred = transferred.saturating_add(n as u64);
                on_progress(transferred, total);
            }
            if let Some(old) = &old {
                local.set_permissions(old.permissions()).await?;
            }
            local.sync_all().await?;
            Ok(transferred)
        }
        .await;
        drop(local);
        let done = match fetched {
            Ok(n) => tokio::fs::rename(&part, &target)
                .await
                .map(|()| n)
                .map_err(SftpError::from),
            Err(e) => Err(e),
        };
        if done.is_err() {
            let _ = tokio::fs::remove_file(&part).await;
        }
        done
    }

    /// [`SftpClient::download_file`] for at most `max` bytes, whatever the server says.
    ///
    /// # Errors
    /// [`SftpError::TooLarge`] if there is more. Nothing is left here then.
    pub async fn download_bounded(
        &self,
        remote_path: &str,
        local_path: &Path,
        max: u64,
    ) -> Result<u64, SftpError> {
        let too_much = AtomicBool::new(false);
        self.download_file(remote_path, local_path, &too_much, |n, _| {
            too_much.store(n > max, Ordering::Relaxed);
        })
        .await
        .map_err(|e| match e {
            SftpError::Cancelled => SftpError::TooLarge,
            e => e,
        })
    }

    /// Upload a file, or a folder with everything in it. Symlinks inside folders are skipped.
    ///
    /// # Errors
    /// Same as [`SftpClient::upload_file`].
    pub async fn upload_path<F>(
        &self,
        local: &Path,
        remote: &str,
        cancel: &AtomicBool,
        mut on_progress: F,
    ) -> Result<u64, SftpError>
    where
        F: FnMut(u64, Option<u64>),
    {
        if !tokio::fs::metadata(local).await?.is_dir() {
            return self.upload_file(local, remote, cancel, on_progress).await;
        }
        let mut done = 0;
        let mut folders = vec![(local.to_path_buf(), remote.to_owned())];
        while let Some((dir, target)) = folders.pop() {
            // It may already exist; listing it tells that apart from a real failure.
            if let Err(e) = self.mkdir(&target).await
                && self.list_dir(&target).await.is_err()
            {
                return Err(e);
            }
            let mut entries = tokio::fs::read_dir(&dir).await?;
            while let Some(entry) = entries.next_entry().await? {
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    return Err(SftpError::BadName(name.to_string_lossy().into_owned()));
                };
                let to = format!("{}/{name}", target.trim_end_matches('/'));
                let kind = entry.file_type().await?;
                if kind.is_dir() {
                    folders.push((entry.path(), to));
                } else if kind.is_file() {
                    let before = done;
                    done += self
                        .upload_file(&entry.path(), &to, cancel, |n, _| {
                            on_progress(before + n, None);
                        })
                        .await?;
                }
            }
        }
        Ok(done)
    }

    /// Download a file, or a folder with everything in it. Symlinks inside folders are skipped.
    ///
    /// # Errors
    /// Same as [`SftpClient::download_file`], and [`SftpError::BadName`] if the server
    /// sends a name that would escape the target folder.
    pub async fn download_path<F>(
        &self,
        remote: &str,
        local: &Path,
        cancel: &AtomicBool,
        mut on_progress: F,
    ) -> Result<u64, SftpError>
    where
        F: FnMut(u64, Option<u64>),
    {
        let meta = self
            .inner
            .metadata(remote)
            .await
            .map_err(|e| SftpError::Protocol(e.to_string()))?;
        if !meta.is_dir() {
            let name = remote.rsplit('/').next().unwrap_or_default();
            if !fits_here(name) {
                return Err(SftpError::BadName(name.to_owned()));
            }
            return self.download_file(remote, local, cancel, on_progress).await;
        }
        let mut done = 0;
        let mut seen = 0;
        let mut folders = vec![(remote.to_owned(), local.to_path_buf(), 0)];
        while let Some((dir, target, depth)) = folders.pop() {
            if cancel.load(Ordering::Relaxed) {
                return Err(SftpError::Cancelled);
            }
            tokio::fs::create_dir_all(&target).await?;
            for entry in self.list_as_sent(&dir).await? {
                seen += 1;
                if seen > MAX_ENTRIES || depth > MAX_DEPTH {
                    return Err(SftpError::TooManyFiles);
                }
                if !is_plain_name(&entry.name) {
                    return Err(SftpError::BadName(entry.name));
                }
                let to = target.join(&entry.name);
                match entry.kind {
                    EntryKind::Directory => folders.push((entry.path, to, depth + 1)),
                    EntryKind::File => {
                        let before = done;
                        done += self
                            .download_file(&entry.path, &to, cancel, |n, _| {
                                on_progress(before + n, None);
                            })
                            .await?;
                    }
                    EntryKind::Symlink | EntryKind::Other => {}
                }
            }
        }
        Ok(done)
    }

    /// Copy a file or folder from this server to another one, through this computer and without
    /// storing anything here. Symlinks inside folders are skipped.
    ///
    /// `to` may be the same machine: a file copied onto itself survives, and a folder copied
    /// into itself ends.
    ///
    /// # Errors
    /// Same as [`SftpClient::download_path`].
    pub async fn copy_path_to<F>(
        &self,
        from: &str,
        to: &SftpClient,
        target: &str,
        cancel: &AtomicBool,
        mut on_progress: F,
    ) -> Result<u64, SftpError>
    where
        F: FnMut(u64, Option<u64>),
    {
        let meta = self
            .inner
            .metadata(from)
            .await
            .map_err(|e| SftpError::Protocol(e.to_string()))?;
        let mut files = Vec::new();
        let mut total = 0u64;
        if meta.is_dir() {
            // Everything is listed before anything is written, so the copy can't find itself.
            let mut folders = vec![(from.to_owned(), target.trim_end_matches('/').to_owned())];
            let mut next = 0;
            while let Some((dir, into)) = folders.get(next).cloned() {
                next += 1;
                if cancel.load(Ordering::Relaxed) {
                    return Err(SftpError::Cancelled);
                }
                let depth = dir
                    .matches('/')
                    .count()
                    .saturating_sub(from.matches('/').count());
                for entry in self.list_as_sent(&dir).await? {
                    if files.len() + folders.len() > MAX_ENTRIES || depth > MAX_DEPTH {
                        return Err(SftpError::TooManyFiles);
                    }
                    if !is_plain_name(&entry.name) {
                        return Err(SftpError::BadName(entry.name));
                    }
                    let path = format!("{into}/{}", entry.name);
                    match entry.kind {
                        EntryKind::Directory => folders.push((entry.path, path)),
                        EntryKind::File => {
                            total = total.saturating_add(entry.size);
                            files.push((entry.path, path, entry.permissions));
                        }
                        EntryKind::Symlink | EntryKind::Other => {}
                    }
                }
            }
            for (_, dir) in &folders {
                if let Err(e) = to.mkdir(dir).await
                    && to.list_dir(dir).await.is_err()
                {
                    return Err(e);
                }
            }
        } else {
            total = meta.size.unwrap_or(0);
            let mode = meta.permissions.unwrap_or(0);
            files.push((from.to_owned(), target.to_owned(), mode));
        }

        let mut done = 0u64;
        for (source, path, mode) in files {
            let part = part_name(&path);
            let copied = self
                .copy_file_to(&source, to, &part, mode & 0o777, cancel, |n| {
                    on_progress(done + n, Some(total));
                })
                .await;
            let size = match copied {
                Ok(n) => n,
                Err(e) => {
                    let _ = to.remove_file(&part).await;
                    return Err(e);
                }
            };
            done += size;
            to.put_in_place(&part, &path, size).await?;
        }
        Ok(done)
    }

    async fn copy_file_to(
        &self,
        from: &str,
        to: &SftpClient,
        target: &str,
        mode: u32,
        cancel: &AtomicBool,
        mut on_progress: impl FnMut(u64),
    ) -> Result<u64, SftpError> {
        let mut source = self.inner.open(from).await.map_err(protocol)?;
        // Made with its rights: whoever opens it before a later chmod could read all that follows.
        let make = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
        let mut sink = to
            .open_with_mode(target, make, (mode != 0).then_some(mode))
            .await
            .map_err(protocol)?;
        if mode != 0 {
            // Again, for what the server's umask took away.
            to.chmod(target, mode).await?;
        }
        let mut buf = vec![0u8; STREAM_CHUNK_SIZE];
        let mut copied = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(SftpError::Cancelled);
            }
            let n = source.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            sink.write_all(&buf[..n]).await?;
            copied = copied.saturating_add(n as u64);
            on_progress(copied);
        }
        sink.flush().await?;
        // The rename that follows needs every write to have arrived.
        sink.shutdown().await?;
        Ok(copied)
    }

    /// Close the SFTP subsystem cleanly.
    ///
    /// # Errors
    /// Returns [`SftpError::Protocol`] if closing fails.
    pub async fn close(self) -> Result<(), SftpError> {
        self.inner
            .close()
            .await
            .map_err(|e| SftpError::Protocol(e.to_string()))
    }
}

/// More files of one name than this are a mistake.
const MAX_SAME_NAME: u32 = 100;

/// `notes.txt`, `notes (2).txt`, `notes (3).txt` and so on.
fn numbered(name: &str, n: u32) -> String {
    if n < 2 {
        return name.to_owned();
    }
    match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() => format!("{stem} ({n}).{end}"),
        _ => format!("{name} ({n})"),
    }
}

/// Where a file is written until it is whole. A new name each time, so that two transfers to the
/// same file don't mix.
fn part_name(path: &str) -> String {
    let (dir, name) = match path.rsplit_once('/') {
        Some((dir, name)) => (format!("{dir}/"), name),
        None => (String::new(), path),
    };
    // Most systems allow 255 bytes, and the rest takes 45.
    let mut short = name;
    while short.len() > 200 {
        short = &short[..short.floor_char_boundary(short.len() - 1)];
    }
    format!("{dir}.{short}.{}.acorn-part", uuid::Uuid::now_v7().simple())
}

/// The permissions of a local file that only its owner may read.
#[cfg(unix)]
fn private_mode(meta: &std::fs::Metadata) -> Option<u32> {
    let mode = std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o777;
    (mode & 0o077 == 0).then_some(mode)
}

#[cfg(not(unix))]
fn private_mode(_: &std::fs::Metadata) -> Option<u32> {
    None
}

/// Send a local file into an open remote one, and wait until the server has all of it.
async fn send(
    local_path: &Path,
    mut sink: File,
    cancel: &AtomicBool,
    on_progress: &mut impl FnMut(u64),
) -> Result<u64, SftpError> {
    let mut local = tokio::fs::File::open(local_path).await?;
    let mut buf = vec![0u8; STREAM_CHUNK_SIZE];
    let mut sent = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(SftpError::Cancelled);
        }
        let n = local.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        sink.write_all(&buf[..n]).await?;
        sent = sent.saturating_add(n as u64);
        on_progress(sent);
    }
    sink.flush().await?;
    sink.shutdown().await?;
    Ok(sent)
}

/// `a\..\b` and `a:b` are names on a server, but paths on Windows.
fn fits_here(name: &str) -> bool {
    !(cfg!(windows) && name.contains(['\\', ':']))
}

/// A server picks the names in a listing, so one like `../.bashrc` must not be followed.
fn is_plain_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', '\0']) && fits_here(name)
}

#[cfg(test)]
mod tests {
    use super::{is_plain_name, transfer_config};

    #[test]
    fn names_from_the_server_cannot_leave_the_folder() {
        for bad in ["", ".", "..", "../x", "/etc/passwd", "a/b", "a\\b", "a\0b"] {
            assert!(!is_plain_name(bad), "{bad:?}");
        }
        for ok in ["a.txt", "..hidden", "with space", "ünï"] {
            assert!(is_plain_name(ok), "{ok:?}");
        }
    }

    #[test]
    fn uploads_keep_two_megabytes_in_flight() {
        let cfg = transfer_config();
        let in_flight = cfg.max_concurrent_writes * cfg.max_write_packet_len as usize;
        assert!(in_flight >= 2 * 1024 * 1024, "only {in_flight} bytes");
    }
}
