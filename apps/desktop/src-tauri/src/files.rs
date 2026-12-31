//! Local folder listing and SFTP transfers for the two-pane file view.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use core_sftp::{SftpError, TransferDirection, TransferJob, TransferQueue};
use serde::Serialize;
use tauri::State;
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

/// Copy a file or folder to or from the server. Progress shows up in `sftp_transfers`.
#[tauri::command]
pub(crate) async fn sftp_transfer(
    state: State<'_, AppState>,
    session_id: String,
    direction: TransferDirection,
    local_path: String,
    remote_path: String,
) -> Result<TransferJob, String> {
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
