//! Local folder listing and SFTP transfers for the two-pane file view.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use core_sftp::{SftpError, TransferDirection, TransferJob, TransferQueue};
use core_ssh::shell_quote;
use serde::Serialize;
use tauri::State;
use tauri::ipc::{InvokeBody, Request};
use uuid::Uuid;

use crate::m2_m5::open_sftp_for_session;
use crate::{AppState, user_home};

#[derive(Serialize)]
pub(crate) struct LocalEntryDto {
    name: String,
    path: String,
    kind: &'static str,
    is_dir: bool,
    size: u64,
    modified_at: Option<u64>,
}

/// List a folder on this computer; no path means the home folder. Names and sizes only:
/// file contents never go through the webview.
#[tauri::command(async)]
pub(crate) fn local_list_dir(
    state: State<'_, AppState>,
    path: Option<String>,
) -> Result<(String, Option<String>, Vec<LocalEntryDto>), String> {
    crate::remote::must_be_open(&state)?;
    let path = match path {
        Some(p) => PathBuf::from(p),
        None => user_home().ok_or_else(|| "home folder not found".to_owned())?,
    };
    list_local(&path).map_err(|e| format!("{}: {e}", path.display()))
}

fn list_local(path: &Path) -> std::io::Result<(String, Option<String>, Vec<LocalEntryDto>)> {
    let path = std::path::absolute(path)?;
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(&path)?.flatten() {
        // Follow links, so a linked folder opens like a folder. A broken one stays a link.
        let meta = std::fs::metadata(entry.path());
        let is_dir = meta.as_ref().is_ok_and(std::fs::Metadata::is_dir);
        entries.push(LocalEntryDto {
            name: entry.file_name().to_string_lossy().into_owned(),
            path: entry.path().to_string_lossy().into_owned(),
            kind: match &meta {
                Ok(m) if m.is_dir() => "directory",
                Ok(m) if m.is_file() => "file",
                Ok(_) => "other",
                Err(_) => "symlink",
            },
            is_dir,
            size: meta.as_ref().map_or(0, std::fs::Metadata::len),
            modified_at: meta
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs()),
        });
    }
    Ok((
        path.to_string_lossy().into_owned(),
        path.parent().map(|p| p.to_string_lossy().into_owned()),
        entries,
    ))
}

/// Acorn's own files: every vault and what lies beside it, and each folder they are in, because a
/// folder is copied whole. The Files page has no business there, and a page that was taken over
/// must not be able to send them away or put others in their place.
fn is_our_own(path: &Path, database: &Path, shared: Option<&Path>) -> bool {
    let (Ok(path), Some(beside)) = (std::path::absolute(path), database.parent()) else {
        return true;
    };
    // As the disk sees it, without links. What doesn't exist yet goes by the folder it will be in.
    let real = path.ancestors().find_map(|a| {
        let rest = path.strip_prefix(a).ok()?;
        Some(a.canonicalize().ok()?.join(rest))
    });
    let Some(real) = real else {
        return true;
    };
    let touches = |ours: &Path| real.starts_with(ours) || ours.starts_with(&real);
    if shared
        .and_then(|s| s.canonicalize().ok())
        .is_some_and(|s| touches(&s))
    {
        return true;
    }
    let Ok(beside) = beside.canonicalize() else {
        return false;
    };
    // Someone may keep the vault in a folder with other things. Then only its own files count:
    // the database and what SQLite puts next to it, in any case, as Windows and macOS see them.
    let small = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    beside.starts_with(&real)
        || (real.parent() == Some(beside.as_path()) && small(&real).starts_with(&small(database)))
}

/// Copy a file or folder to or from the server. Progress shows up in `sftp_transfers`.
#[tauri::command]
pub(crate) async fn sftp_transfer(
    state: State<'_, AppState>,
    session_id: String,
    direction: TransferDirection,
    local_path: String,
    remote_path: String,
) -> Result<TransferJob, String> {
    if is_our_own(
        Path::new(&local_path),
        &state.db_path,
        core_platform::own_dir().as_deref(),
    ) {
        return Err(
            "Acorn keeps your vault there. To copy the vault, make a backup on the page Vault & sync."
                .to_owned(),
        );
    }
    let queue = state.transfer_queue.lock().await.clone();
    if queue.list().len() > 32 {
        queue.clear_finished();
    }
    let local = PathBuf::from(&local_path);
    let total = std::fs::metadata(&local)
        .ok()
        .filter(|m| direction == TransferDirection::Upload && m.is_file())
        .map(|m| m.len());
    let (id, cancel) = queue.enqueue(direction, local.clone(), remote_path.clone(), total);
    queue.mark_running(id);

    let progress = |done, total| queue.update_progress(id, done, total);
    let result = match open_sftp_for_session(&state, &session_id).await {
        Ok(sftp) => {
            let moved = match direction {
                TransferDirection::Upload => {
                    sftp.upload_path(&local, &remote_path, &cancel, progress)
                        .await
                }
                TransferDirection::Download => {
                    sftp.download_path(&remote_path, &local, &cancel, progress)
                        .await
                }
                TransferDirection::Between => {
                    Err(SftpError::Protocol("this needs two servers".to_owned()))
                }
            };
            let _ = sftp.close().await;
            moved.map(Some).or_else(|e| match e {
                SftpError::Cancelled => Ok(None),
                e => Err(e.to_string()),
            })
        }
        Err(e) => Err(e),
    };
    finish(&queue, id, result)
}

/// As much as the page may hand over at once. It passes through memory several times.
const MAX_PUT_BYTES: usize = 32 * 1024 * 1024;

/// Put a file that was pasted or dropped into a terminal on its server, under a name that is free
/// there. The content is the body of the request; session, folder and name are in its headers.
/// Returns the path as a shell reads it.
#[tauri::command]
pub(crate) async fn files_put(
    state: State<'_, AppState>,
    request: Request<'_>,
) -> Result<String, String> {
    let header = |name: &str| {
        let value = request.headers().get(name)?.to_str().ok()?;
        percent_decode(value)
    };
    let missing = || "the page sent an incomplete request".to_owned();
    let session = header("session").ok_or_else(missing)?;
    let folder = header("folder").ok_or_else(missing)?;
    let name = header("name").ok_or_else(missing)?;
    let bytes = match request.body() {
        InvokeBody::Raw(bytes) => bytes.clone(),
        // Tauri's fallback transport can only carry JSON.
        InvokeBody::Json(v) => serde_json::from_value(v.clone()).map_err(|e| e.to_string())?,
    };
    if bytes.len() > MAX_PUT_BYTES {
        return Err("That file is too large to drop here. Copy it on the Files page.".to_owned());
    }
    let sftp = open_sftp_for_session(&state, &session).await?;
    let put = sftp.put_new(&folder, &name, &bytes).await;
    let _ = sftp.close().await;
    as_word(&put.map_err(|e| e.to_string())?)
}

/// Headers carry ASCII only, so the page encodes what goes into them.
fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = text.bytes();
    let mut out = Vec::with_capacity(text.len());
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let digit = |b: Option<u8>| char::from(b?).to_digit(16);
        out.push(u8::try_from(digit(bytes.next())? * 16 + digit(bytes.next())?).ok()?);
    }
    String::from_utf8(out).ok()
}

/// A path as one word for the shell, in quotes only if it needs them. The server names the folder,
/// and the word is typed into a terminal, where a control character is a key.
fn as_word(path: &str) -> Result<String, String> {
    if path.chars().any(char::is_control) {
        return Err("The file is on the server, in a folder whose name can't be typed.".to_owned());
    }
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"/._-+=:,@".contains(&b);
    Ok(if path.bytes().all(plain) {
        path.to_owned()
    } else {
        shell_quote(path)
    })
}

/// Copy a file or folder from one connected server to another.
#[tauri::command]
pub(crate) async fn sftp_copy_between(
    state: State<'_, AppState>,
    from_session: String,
    from_path: String,
    session_id: String,
    remote_path: String,
) -> Result<TransferJob, String> {
    let queue = state.transfer_queue.lock().await.clone();
    if queue.list().len() > 32 {
        queue.clear_finished();
    }
    let (id, cancel) = queue.enqueue(
        TransferDirection::Between,
        PathBuf::from(&from_path),
        remote_path.clone(),
        None,
    );
    queue.mark_running(id);
    let progress = |done, total| queue.update_progress(id, done, total);
    let run = async {
        let from = open_sftp_for_session(&state, &from_session).await?;
        let to = open_sftp_for_session(&state, &session_id).await?;
        let moved = from
            .copy_path_to(&from_path, &to, &remote_path, &cancel, progress)
            .await;
        let _ = from.close().await;
        let _ = to.close().await;
        moved.map(Some).or_else(|e| match e {
            SftpError::Cancelled => Ok(None),
            e => Err(e.to_string()),
        })
    };
    let result = run.await;
    finish(&queue, id, result)
}

/// Record how a transfer ended. `None` means cancelled.
fn finish(
    queue: &TransferQueue,
    id: Uuid,
    result: Result<Option<u64>, String>,
) -> Result<TransferJob, String> {
    match result {
        Ok(Some(bytes)) => {
            queue.update_progress(id, bytes, Some(bytes));
            queue.mark_completed(id);
        }
        Ok(None) => {} // `cancel` already marked it
        Err(e) => queue.mark_failed(id, e),
    }
    queue
        .list()
        .into_iter()
        .find(|t| t.id == id)
        .ok_or_else(|| "transfer record missing".to_owned())
}

#[tauri::command]
pub(crate) async fn sftp_cancel(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let id = Uuid::parse_str(&id).map_err(|e| e.to_string())?;
    state.transfer_queue.lock().await.cancel(id);
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_vault_is_never_copied_as_a_file() {
        let base = std::env::temp_dir().join(format!("acorn-own-{}", Uuid::now_v7()));
        let shared = base.join("share").join("acorn-ssh");
        let work = shared.join("vaults").join("work");
        std::fs::create_dir_all(work.join("edits")).unwrap();
        let usual = shared.join("vault.db");
        std::fs::write(&usual, "").unwrap();
        // In the window of one vault, the others count too.
        for db in [&usual, &work.join("vault.db")] {
            let ours = |p: &Path| is_our_own(p, db, Some(&shared));
            for own in [
                usual.clone(),
                shared.clone(),
                shared.join("vault.db-wal"),
                shared.join("new/file"),
                shared.join("vaults/other/vault.db"),
                work.join("edits/../vault.db"),
                work.join("edits/a.txt"),
                // A folder is copied with all that is in it.
                base.join("share"),
                base.clone(),
            ] {
                assert!(ours(&own), "{}", own.display());
            }
            assert!(!ours(&base.join("notes.txt")) && !ours(&base.join("share/other")));
            #[cfg(unix)]
            {
                let _ = std::os::unix::fs::symlink(&shared, base.join("link"));
                assert!(ours(&base.join("link/vault.db")));
            }
        }

        // A vault of one's own choice, among other files.
        let db = base.join("my.db");
        std::fs::write(&db, "").unwrap();
        for own in ["my.db", "my.db-wal", "MY.DB-wal", "."] {
            assert!(is_our_own(&base.join(own), &db, None), "{own}");
        }
        assert!(!is_our_own(&base.join("notes.txt"), &db, None));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_path_is_one_word_for_the_shell() {
        let word = |path| as_word(path).unwrap();
        assert_eq!(word("/tmp/pasted-1.png"), "/tmp/pasted-1.png");
        assert_eq!(word("/srv/my app"), "'/srv/my app'");
        assert_eq!(word("/srv/$(reboot)"), "'/srv/$(reboot)'");
        assert_eq!(word("/srv/~x;ls"), "'/srv/~x;ls'");
        for bad in ["/srv/a\nreboot\n", "/srv/\u{3}", "/srv/\u{1b}[201~"] {
            assert!(as_word(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn what_the_page_encoded_is_read_back() {
        assert_eq!(percent_decode("a%20b%C3%A9.png").unwrap(), "a b\u{e9}.png");
        for bad in ["%", "%2", "%zz", "%ff"] {
            assert_eq!(percent_decode(bad), None, "{bad}");
        }
    }

    #[test]
    fn local_listing_has_folders_sizes_and_a_way_up() {
        let dir = std::env::temp_dir().join(format!("acorn-files-{}", Uuid::now_v7()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), "hello").unwrap();
        let (path, parent, mut entries) = list_local(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(path, dir.to_string_lossy());
        // As paths: the system's own may end in a slash, or a backslash on Windows.
        assert_eq!(Path::new(&parent.unwrap()), std::env::temp_dir());
        assert_eq!((entries[0].size, entries[0].is_dir), (5, false));
        assert!(entries[1].is_dir);
    }
}
