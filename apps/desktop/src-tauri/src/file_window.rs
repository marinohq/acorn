//! The system's own window for choosing a file or folder. The page only says what it needs, and
//! gets the path that the user picked there. So it can't look around by itself.

use std::sync::atomic::{AtomicBool, Ordering};

use rfd::{AsyncFileDialog, MessageDialog, MessageLevel};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Wanted {
    SyncFolder,
    /// To restore from.
    Backup,
    /// To write one.
    NewBackup,
    OtherApp,
}

static OPEN: AtomicBool = AtomicBool::new(false);

/// One window at a time, and free again however it ends.
struct Only;

impl Only {
    fn take() -> Option<Self> {
        (!OPEN.swap(true, Ordering::AcqRel)).then_some(Self)
    }
}

impl Drop for Only {
    fn drop(&mut self) {
        OPEN.store(false, Ordering::Release);
    }
}

/// `None` if the user closed the window without choosing.
#[tauri::command]
pub(crate) async fn path_choose(
    window: tauri::WebviewWindow,
    what: Wanted,
) -> Result<Option<String>, String> {
    let Some(only) = Only::take() else {
        return Ok(None);
    };
    let (send, chosen) = tokio::sync::oneshot::channel();
    let parent = window.clone();
    // macOS shows such windows from its main thread only.
    window
        .run_on_main_thread(move || {
            let dialog = AsyncFileDialog::new().set_parent(&parent);
            let picked: std::pin::Pin<Box<dyn Future<Output = _> + Send>> = match what {
                Wanted::SyncFolder => {
                    Box::pin(dialog.set_title("Choose the sync folder").pick_folder())
                }
                Wanted::Backup => Box::pin(
                    dialog
                        .set_title("Choose the backup")
                        .add_filter("Backups (.age)", &["age"])
                        .add_filter("All files", &["*"])
                        .pick_file(),
                ),
                Wanted::NewBackup => Box::pin(
                    dialog
                        .set_title("Save the backup as")
                        .set_file_name("acorn-backup.age")
                        .save_file(),
                ),
                Wanted::OtherApp => Box::pin(
                    dialog
                        .set_title("Choose the file of the other app")
                        .pick_file(),
                ),
            };
            tauri::async_runtime::spawn(async move {
                let _ = send.send(picked.await.map(|f| f.path().to_owned()));
                drop(only);
            });
        })
        .map_err(|e| e.to_string())?;
    chosen
        .await
        .ok()
        .flatten()
        .map(|path| {
            path.into_os_string()
                .into_string()
                .map_err(|_| "That name has characters Acorn can't read. Rename it first.".into())
        })
        .transpose()
}

/// For a problem before there is a window of our own to show it in.
pub(crate) fn say(problem: &str) {
    MessageDialog::new()
        .set_level(MessageLevel::Error)
        .set_title("Acorn")
        .set_description(problem)
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_window_at_a_time() {
        let first = Only::take();
        assert!(first.is_some());
        assert!(Only::take().is_none());
        drop(first);
        assert!(Only::take().is_some());
    }
}
