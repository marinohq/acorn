//! Session recordings (asciicast). Written to disk as they happen, so a long one doesn't fill
//! the memory and a crash loses half a second at most.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

#[derive(Default)]
pub(crate) struct Recordings(Mutex<(u32, HashMap<u32, File>)>);

#[derive(Serialize)]
pub(crate) struct RecordingDto {
    id: u32,
    path: PathBuf,
}

/// A new file for `title`, never an existing one. Only its owner can read it: a terminal
/// shows things nobody else on the computer should see.
fn create(folder: &Path, title: &str) -> std::io::Result<(File, PathBuf)> {
    let safe: String = title
        .chars()
        .take(60)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    for n in 1.. {
        let path = folder.join(if n == 1 {
            format!("acorn-{safe}.cast")
        } else {
            format!("acorn-{safe}-{n}.cast")
        });
        match options.open(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 10_000 => {}
            other => return other.map(|f| (f, path)),
        }
    }
    unreachable!("the loop above always returns")
}

impl Recordings {
    /// `still_open` says whether the vault is. Asked while the list is held: locking first says
    /// that it is locked, and then empties the list.
    fn start(
        &self,
        folder: &Path,
        title: &str,
        still_open: impl Fn() -> bool,
    ) -> Result<RecordingDto, String> {
        let (file, path) = create(folder, title)
            .map_err(|e| format!("couldn't create a file in {}: {e}", folder.display()))?;
        let mut open = self.0.lock().map_err(|e| e.to_string())?;
        if !still_open() {
            drop((open, file));
            let _ = std::fs::remove_file(&path);
            return Err("vault is locked".to_owned());
        }
        open.0 += 1;
        let id = open.0;
        open.1.insert(id, file);
        Ok(RecordingDto { id, path })
    }

    fn append(&self, id: u32, text: &str) -> Result<(), String> {
        let mut open = self.0.lock().map_err(|e| e.to_string())?;
        let file = open.1.get_mut(&id).ok_or("that recording has ended")?;
        file.write_all(text.as_bytes()).map_err(|e| e.to_string())
    }

    /// When the vault locks: nothing is written from then on.
    pub(crate) fn stop_all(&self) {
        if let Ok(mut open) = self.0.lock() {
            open.1.clear();
        }
    }

    fn stop(&self, id: u32) {
        if let Ok(mut open) = self.0.lock() {
            open.1.remove(&id);
        }
    }
}

/// Start a recording in the user's Downloads folder.
#[tauri::command]
pub(crate) fn recording_start(
    app: AppHandle,
    state: State<'_, crate::AppState>,
    title: String,
) -> Result<RecordingDto, String> {
    let locks = state.lock_count();
    crate::remote::must_be_open(&state)?;
    let folder = app
        .path()
        .download_dir()
        .ok()
        .filter(|d| d.is_dir())
        .map_or_else(|| app.path().home_dir(), Ok)
        .map_err(|e| e.to_string())?;
    state
        .recordings
        .start(&folder, &title, || state.lock_count() == locks)
}

#[tauri::command]
pub(crate) fn recording_append(
    state: State<'_, crate::AppState>,
    id: u32,
    text: String,
) -> Result<(), String> {
    state.recordings.append(id, &text)
}

#[tauri::command]
pub(crate) fn recording_stop(state: State<'_, crate::AppState>, id: u32) {
    state.recordings.stop(id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_to_a_private_new_file() {
        let folder = std::env::temp_dir().join(format!("acorn-rec-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let r = Recordings::default();
        let one = r.start(&folder, "../../etc/x y", || true).unwrap();
        let two = r.start(&folder, "../../etc/x y", || true).unwrap();
        assert_eq!(one.path.parent(), Some(folder.as_path()));
        assert_ne!(one.path, two.path);
        r.append(one.id, "a\n").unwrap();
        r.append(one.id, "b\n").unwrap();
        r.stop(one.id);
        assert!(r.append(one.id, "c\n").is_err());
        assert_eq!(std::fs::read_to_string(&one.path).unwrap(), "a\nb\n");
        assert_eq!(std::fs::read_to_string(&two.path).unwrap(), "");
        // Locked while the file was made: nothing stays behind.
        let files = || std::fs::read_dir(&folder).unwrap().count();
        let before = files();
        assert!(r.start(&folder, "late", || false).is_err());
        assert_eq!(files(), before);
        // As when the vault locks.
        r.stop_all();
        assert!(r.append(two.id, "late\n").is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&one.path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
