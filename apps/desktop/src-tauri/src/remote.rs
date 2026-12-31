//! Things done on a connected server beside its terminal: run one command, ask which system it
//! runs, and edit a file with the text editor of this computer.

use std::fs::{File, TryLockError};
use std::io::{Seek, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use core_domain::{ItemId, ItemPayload};
use core_sftp::{SftpClient, SftpError};
use core_ssh::Session;
use serde::Serialize;
use tauri::State;
use tauri::ipc::Channel;
use uuid::Uuid;

use crate::AppState;
use crate::import::store_item;

const MAX_OUTPUT: usize = 256 * 1024;
const TIME_LIMIT: Duration = Duration::from_secs(30);
/// Nobody edits more than this by hand, and all of it is sent again on every save.
const MAX_EDIT_BYTES: u64 = 10 * 1024 * 1024;
const LOOK_EVERY: Duration = Duration::from_secs(1);

async fn session(state: &AppState, id: &str) -> Result<Arc<Session>, String> {
    let sessions = state.sessions.lock().await;
    sessions
        .get(id)
        .map(|h| Arc::clone(&h.session))
        .ok_or_else(|| "that session is closed".to_owned())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RunDto {
    output: String,
    errors: String,
    status: Option<u32>,
}

/// Run a command beside the terminal and return what it printed. It is the user's own text,
/// shown to them before it runs, so it goes to the server's shell as it is.
#[tauri::command]
pub(crate) async fn session_run(
    state: State<'_, AppState>,
    session_id: String,
    command: String,
) -> Result<RunDto, String> {
    let out = session(&state, &session_id)
        .await?
        .exec_bounded(&command, MAX_OUTPUT, TIME_LIMIT)
        .await
        .map_err(|e| e.to_string())?;
    Ok(RunDto {
        output: String::from_utf8_lossy(&out.stdout).into_owned(),
        errors: String::from_utf8_lossy(&out.stderr).into_owned(),
        status: out.exit_status,
    })
}

/// The system in the output of `cat /etc/os-release; uname -s`.
fn system_name(text: &str) -> Option<String> {
    let plain = |s: &str| {
        let s = s.trim().trim_matches(['"', '\'']).to_lowercase();
        let ok = !s.is_empty()
            && s.len() <= 32
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
        ok.then_some(s)
    };
    if let Some(id) = text.lines().find_map(|l| l.strip_prefix("ID=")) {
        return plain(id);
    }
    match text.lines().last()?.trim() {
        "Darwin" => Some("macos".to_owned()),
        kernel @ ("Linux" | "FreeBSD" | "OpenBSD" | "NetBSD" | "SunOS") => plain(kernel),
        _ => None, // A router's menu, or a shell that knows neither command.
    }
}

/// Ask a server once which system it runs and remember it. Only reads.
#[tauri::command]
pub(crate) async fn host_detect_os(
    state: State<'_, AppState>,
    session_id: String,
    host_id: String,
) -> Result<Option<String>, String> {
    let id: ItemId = host_id
        .parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())?;
    let out = session(&state, &session_id)
        .await?
        .exec_bounded(
            "cat /etc/os-release 2>/dev/null; uname -s",
            16 * 1024,
            Duration::from_secs(5),
        )
        .await
        .map_err(|e| e.to_string())?;
    let Some(os) = system_name(&String::from_utf8_lossy(&out.stdout)) else {
        return Ok(None);
    };
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    crate::sync::reload_if_changed(&state, active)?;
    let Some((meta, host)) = active.index.host(id) else {
        return Ok(None);
    };
    if host.os.as_deref() != Some(&os) {
        let (meta, mut host) = (meta.bumped(), host.clone());
        host.os = Some(os.clone());
        store_item(&state, active, meta, ItemPayload::Host(host))?;
    }
    Ok(Some(os))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub(crate) enum EditEvent {
    /// The server has what was saved here.
    Saved,
    /// Somebody changed the file on the server meanwhile. Nothing was overwritten.
    Conflict,
    Failed {
        message: String,
    },
    /// The connection is gone, and nothing is sent any more. `copy` is the file on this computer
    /// if the server doesn't have all that was saved there; without it, the copy was deleted.
    Ended {
        copy: Option<String>,
    },
}

/// The last part of a server's path, if it can be a file name here.
fn file_name(remote: &str) -> Option<&str> {
    let name = remote.rsplit('/').next()?;
    let mut parts = Path::new(name).components();
    let single = matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none();
    (single && !name.contains(['\\', ':', '\0'])).then_some(name)
}

/// Time and size of a file. Differs after every save.
type Look = (SystemTime, u64);

fn look_at(file: &Path) -> Option<Look> {
    let meta = std::fs::metadata(file).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// The clock for file times stands still for up to 16 ms on Windows. Two saves in one step look
/// the same if they are equally long, so a file saved just now can't be told from the next save.
const CLOCK_STEP: Duration = Duration::from_millis(50);

/// Whether every later save will look different. A time that lies ahead says nothing about that,
/// but waiting for it could take years.
fn settled(look: Look) -> bool {
    look.0.elapsed().map_or(true, |age| age >= CLOCK_STEP)
}

/// A copy of a server's file, in a folder of its own that only this user can look into.
#[derive(Clone)]
struct LocalCopy {
    folder: PathBuf,
    file: PathBuf,
    /// What the server has. Shared, because nothing is dropped when the app quits.
    sent: Arc<Mutex<Option<Look>>>,
    /// See [`note_of`]. Locked for as long as the copy is being edited, which other programs see,
    /// and which ends by itself after a crash.
    note: Arc<File>,
}

static OPEN_COPIES: Mutex<Vec<LocalCopy>> = Mutex::new(Vec::new());

const KEEP_AFTER_CRASH: Duration = Duration::from_secs(24 * 60 * 60);

fn mark(look: Look) -> String {
    let since = look.0.duration_since(SystemTime::UNIX_EPOCH);
    format!("{} {}", since.map_or(0, |d| d.as_nanos()), look.1)
}

/// Says what of a copy was sent, so that one left by a crash can be told from unsent work. It is
/// beside the folder, because a server's file in the folder may have any name.
fn note_of(folder: &Path) -> PathBuf {
    folder.with_extension("sent")
}

/// The extension of a note that isn't locked yet.
const MAKING: &str = "making";

fn remove(folder: &Path) -> std::io::Result<()> {
    std::fs::remove_dir_all(folder)?;
    let _ = std::fs::remove_file(note_of(folder));
    Ok(())
}

fn in_use(note: &File) -> bool {
    matches!(note.try_lock(), Err(TryLockError::WouldBlock))
}

impl LocalCopy {
    /// Make the folder for a file called `name`. `base` outlives a restart, unlike the system's
    /// folder for temporary files, because unsent work stays here.
    fn new(base: &Path, name: &str) -> std::io::Result<Self> {
        let folder = base.join(Uuid::now_v7().to_string());
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(base)?;
        // Another Acorn may be cleaning up. It looks at a note only once that has its real name,
        // so the lock comes first, then the name, then the folder.
        let making = folder.with_extension(MAKING);
        let note = File::create_new(&making)?;
        let _ = note.try_lock(); // Some network drives can't.
        std::fs::rename(&making, note_of(&folder))?;
        builder.create(&folder)?;
        let copy = Self {
            file: folder.join(name),
            folder,
            sent: Arc::default(),
            note: Arc::new(note),
        };
        OPEN_COPIES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(copy.clone());
        Ok(copy)
    }

    fn sent(&self) -> Option<Look> {
        *self.sent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_sent(&self, look: Option<Look>) {
        *self.sent.lock().unwrap_or_else(PoisonError::into_inner) = look;
        if let Some(look) = look {
            let mut note = &*self.note;
            // If it can't be written, the copy counts as unsent.
            let _ = note
                .set_len(0)
                .and_then(|()| note.rewind())
                .and_then(|()| note.write_all(mark(look).as_bytes()));
        }
    }

    /// Delete the copy if the server has all of it. Otherwise it stays, and this is where it is.
    fn close(&self) -> Option<PathBuf> {
        OPEN_COPIES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|c| c.folder != self.folder);
        self.let_go()
    }

    fn let_go(&self) -> Option<PathBuf> {
        let kept = self.delete_if_sent();
        let _ = self.note.unlock();
        kept
    }

    fn delete_if_sent(&self) -> Option<PathBuf> {
        let now = look_at(&self.file);
        if now.is_some() && now == self.sent() {
            let _ = remove(&self.folder);
            return None;
        }
        if now.is_none() {
            // Never fetched, or an editor is replacing it right now.
            if std::fs::read_dir(&self.folder).ok()?.next().is_none() {
                let _ = remove(&self.folder);
                return None;
            }
            return Some(self.folder.clone());
        }
        Some(self.file.clone())
    }
}

/// Delete the copies of servers' files. For when the app quits. Unsent work stays.
pub(crate) fn delete_copies() {
    let mut open = OPEN_COPIES.lock().unwrap_or_else(PoisonError::into_inner);
    for copy in open.drain(..) {
        copy.let_go();
    }
}

/// A folder of copies from an earlier run, or from a connection that ended.
struct OldCopy {
    id: Uuid,
    folder: PathBuf,
    /// The file that was saved last.
    file: PathBuf,
    changed: SystemTime,
    sent: bool,
}

/// What is in `base`, except copies that are being edited right now, here or in another Acorn.
fn old_copies(base: &Path) -> Vec<OldCopy> {
    let open: Vec<PathBuf> = OPEN_COPIES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|c| c.folder.clone())
        .collect();
    let mut found = Vec::new();
    for entry in std::fs::read_dir(base).into_iter().flatten().flatten() {
        let folder = entry.path();
        // Only folders we made: a link could lead anywhere.
        let Some(id) = entry.file_name().to_str().and_then(|n| n.parse().ok()) else {
            continue;
        };
        if !entry.file_type().is_ok_and(|t| t.is_dir()) || open.contains(&folder) {
            continue;
        }
        let note = note_of(&folder);
        if File::open(&note).is_ok_and(|note| in_use(&note)) {
            continue;
        }
        let marked = std::fs::read_to_string(note).unwrap_or_default();
        let files: Vec<(Look, PathBuf)> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.path())
            // Half a download is nobody's work. After a whole one, any name may be the file's.
            .filter(|p| !marked.is_empty() || p.extension() != Some("acorn-part".as_ref()))
            .filter_map(|p| Some((look_at(&p)?, p)))
            .collect();
        let newest = files.iter().map(|(look, _)| look.0).max();
        // A file beside it that was saved later is unsent work. An older one is an editor's backup.
        let sent = files
            .iter()
            .any(|(look, _)| Some(look.0) == newest && marked == mark(*look));
        if let Some((look, file)) = files.into_iter().max() {
            found.push(OldCopy {
                id,
                folder,
                file,
                changed: look.0,
                sent,
            });
        }
    }
    found
}

/// Delete copies that a crash left behind and that the server has.
fn delete_old_copies(base: &Path) {
    for copy in old_copies(base) {
        let old = copy.changed.elapsed().is_ok_and(|a| a > KEEP_AFTER_CRASH);
        if copy.sent && old {
            let _ = remove(&copy.folder);
        }
    }
    // Notes whose folder is gone, and those a crash left half made.
    for entry in std::fs::read_dir(base).into_iter().flatten().flatten() {
        let note = entry.path();
        if note.extension() == Some(MAKING.as_ref())
            && look_at(&note)
                .and_then(|(changed, _)| changed.elapsed().ok())
                .is_some_and(|age| age > KEEP_AFTER_CRASH)
        {
            let _ = std::fs::remove_file(&note);
        }
        if note.extension() == Some("sent".as_ref())
            && !note.with_extension("").exists()
            && File::open(&note).is_ok_and(|note| !in_use(&note))
        {
            let _ = std::fs::remove_file(note);
        }
    }
}

fn edits_folder(state: &AppState) -> PathBuf {
    state.db_path.with_file_name("edits")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UnsentCopyDto {
    id: String,
    name: String,
    /// Where it is on this computer.
    path: String,
    /// Seconds since 1970.
    changed_at: u64,
}

fn unsent(base: &Path) -> Vec<UnsentCopyDto> {
    let mut copies = old_copies(base);
    copies.retain(|c| !c.sent);
    copies.sort_by_key(|c| std::cmp::Reverse(c.changed));
    copies
        .into_iter()
        .map(|c| UnsentCopyDto {
            id: c.id.to_string(),
            name: c.file.file_name().unwrap_or_default().display().to_string(),
            path: c.file.display().to_string(),
            changed_at: c
                .changed
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
        })
        .collect()
}

fn discard(base: &Path, id: &str) -> Result<(), String> {
    let id: Uuid = id.parse().map_err(|_| "no such copy".to_owned())?;
    let copy = old_copies(base)
        .into_iter()
        .find(|c| c.id == id)
        .ok_or("no such copy, or it is still being edited")?;
    remove(&copy.folder).map_err(|e| e.to_string())
}

pub(crate) fn must_be_open(state: &AppState) -> Result<(), String> {
    let guard = state.active.lock().map_err(|_| "state lock poisoned")?;
    guard.as_ref().map(|_| ()).ok_or("vault is locked".into())
}

/// Files of servers that were saved here and never reached the server. Newest first.
#[tauri::command(async)]
pub(crate) fn edits_unsent(state: State<'_, AppState>) -> Result<Vec<UnsentCopyDto>, String> {
    must_be_open(&state)?;
    Ok(unsent(&edits_folder(&state)))
}

/// Delete one of them for good. The page has asked the user.
#[tauri::command(async)]
pub(crate) fn edits_discard(state: State<'_, AppState>, id: String) -> Result<(), String> {
    must_be_open(&state)?;
    discard(&edits_folder(&state), &id)
}

/// A file from a server and its copy here.
struct Edited {
    sftp: SftpClient,
    remote: String,
    copy: LocalCopy,
    /// The server's file when it was last the same as ours.
    version: (u64, Option<u32>),
    /// The last save that was tried. A failed one isn't repeated until the next save.
    tried: Option<Look>,
}

impl Edited {
    async fn fetch(sftp: SftpClient, remote: String, base: &Path) -> Result<Self, String> {
        let name = file_name(&remote).ok_or("that name can't be used on this computer")?;
        let too_large = || "that file is too large to edit; download it instead".to_owned();
        let version = sftp.version(&remote).await.map_err(|e| e.to_string())?;
        if version.0 > MAX_EDIT_BYTES {
            return Err(too_large());
        }
        delete_old_copies(base);
        let copy = LocalCopy::new(base, name).map_err(|e| e.to_string())?;
        // The server may send more than it said.
        let fetched = sftp
            .download_bounded(&remote, &copy.file, MAX_EDIT_BYTES)
            .await;
        if let Err(e) = fetched {
            copy.close();
            return Err(match e {
                SftpError::TooLarge => too_large(),
                e => e.to_string(),
            });
        }
        tokio::time::sleep(CLOCK_STEP).await;
        let tried = look_at(&copy.file);
        copy.set_sent(tried);
        Ok(Self {
            sftp,
            remote,
            copy,
            version,
            tried,
        })
    }

    /// Send the copy if it was saved since the last time.
    async fn look(&mut self) -> Option<EditEvent> {
        let now = look_at(&self.copy.file)?; // An editor may be replacing it right now.
        if Some(now) == self.tried || !settled(now) {
            return None;
        }
        self.tried = Some(now);
        Some(match self.send(now).await {
            Ok(event) => event,
            Err(message) => EditEvent::Failed { message },
        })
    }

    async fn send(&mut self, saved: Look) -> Result<EditEvent, String> {
        let on_server = self.sftp.version(&self.remote).await;
        if on_server.map_err(|e| e.to_string())? != self.version {
            return Ok(EditEvent::Conflict);
        }
        let never = AtomicBool::new(false);
        self.sftp
            .upload_file(&self.copy.file, &self.remote, &never, |_, _| {})
            .await
            .map_err(|e| e.to_string())?;
        self.copy.set_sent(Some(saved));
        // It is there, even if this question isn't answered. The next save asks before it writes.
        if let Ok(version) = self.sftp.version(&self.remote).await {
            self.version = version;
        }
        Ok(EditEvent::Saved)
    }
}

/// Open a server's file in this computer's text editor, and send it back on every save for as
/// long as the session lives.
#[tauri::command]
pub(crate) async fn remote_edit(
    state: State<'_, AppState>,
    session_id: String,
    path: String,
    on_event: Channel<EditEvent>,
) -> Result<(), String> {
    let session = session(&state, &session_id).await?;
    let sftp = SftpClient::open(&session)
        .await
        .map_err(|e| e.to_string())?;
    drop(session); // Holding it would keep a closed connection open.
    let base = edits_folder(&state);
    let mut edited = Edited::fetch(sftp, path, &base).await?;
    if let Err(e) = core_platform::open_in_text_editor(&edited.copy.file) {
        edited.copy.close();
        return Err(format!("could not open a text editor: {e}"));
    }
    let sessions = Arc::clone(&state.sessions);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            if !sessions.lock().await.contains_key(&session_id) {
                break;
            }
            if let Some(event) = edited.look().await {
                let _ = on_event.send(event);
            }
        }
        let copy = edited.copy.close().map(|p| p.display().to_string());
        let _ = on_event.send(EditEvent::Ended { copy });
    });
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_system_comes_from_what_the_server_says() {
        let ubuntu = "PRETTY_NAME=\"Ubuntu 24.04\"\nVERSION_ID=\"24.04\"\nID=ubuntu\nLinux\n";
        let cases = [
            (ubuntu, Some("ubuntu")),
            ("ID=\"rhel\"\nLinux\n", Some("rhel")),
            ("Darwin\n", Some("macos")),
            ("Linux\n", Some("linux")),
            ("FreeBSD\n", Some("freebsd")),
            ("ID=<script>\nLinux\n", None),
            ("% Invalid input detected\n", None),
            ("", None),
        ];
        for (text, expected) in cases {
            assert_eq!(system_name(text).as_deref(), expected, "{text}");
        }
    }

    #[test]
    fn a_server_cannot_choose_where_the_copy_goes() {
        assert_eq!(file_name("/etc/nginx/nginx.conf"), Some("nginx.conf"));
        assert_eq!(file_name("notes"), Some("notes"));
        for bad in ["/etc/", "/a/..", ".", "", "/a/b\\..\\c", "/a/c:x"] {
            assert_eq!(file_name(bad), None, "{bad}");
        }
    }

    /// The list of open copies is shared by the whole program.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    fn base() -> PathBuf {
        std::env::temp_dir().join(format!("acorn-edits-{}", Uuid::now_v7()))
    }

    fn sent_copy(base: &Path) -> LocalCopy {
        let copy = LocalCopy::new(base, "app.conf").unwrap();
        std::fs::write(&copy.file, "from the server").unwrap();
        std::thread::sleep(CLOCK_STEP);
        copy.set_sent(look_at(&copy.file));
        copy
    }

    /// On Windows, a save right after a transfer looked like what the server had, and was deleted.
    #[test]
    fn a_file_saved_just_now_is_not_taken_for_sent() {
        let now = SystemTime::now();
        assert!(!settled((now, 15)));
        assert!(settled((now - 2 * CLOCK_STEP, 15)));
        assert!(settled((now + Duration::from_secs(3600), 15)));
    }

    #[test]
    fn a_copy_is_private_and_goes_away_once_the_server_has_it() {
        let _one = ONE_AT_A_TIME.lock();
        let base = base();
        let copy = sent_copy(&base);
        #[cfg(unix)]
        for dir in [&base, &copy.folder] {
            use std::os::unix::fs::PermissionsExt;
            let mode = dir.metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        assert_eq!(copy.close(), None);
        assert!(!copy.folder.exists());

        let never_fetched = LocalCopy::new(&base, "x").unwrap();
        assert_eq!(never_fetched.close(), None);
        assert!(!never_fetched.folder.exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    /// Another Acorn may clean up at any moment, also while a copy is being made.
    #[test]
    fn a_new_copy_is_locked_from_the_start() {
        let _one = ONE_AT_A_TIME.lock();
        let base = base();
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            for _ in 0..3 {
                s.spawn(|| {
                    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                        delete_old_copies(&base);
                    }
                });
            }
            let lost = (0..3000)
                .filter(|_| {
                    let copy = LocalCopy::new(&base, "x").unwrap();
                    let locked = File::open(note_of(&copy.folder)).is_ok_and(|n| in_use(&n));
                    copy.close();
                    !locked
                })
                .count();
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            assert_eq!(lost, 0, "copies without a lock");
        });

        // What a crash left in between goes away, but not while it may still be in the making.
        let (fresh, stale) = (base.join("a.making"), base.join("b.making"));
        File::create(&fresh).unwrap();
        let long_ago = SystemTime::now() - 3 * KEEP_AFTER_CRASH;
        File::create(&stale)
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
        delete_old_copies(&base);
        assert!(fresh.exists() && !stale.exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    /// Review R21: the note about what was sent was written over a server's file called `.sent`.
    #[test]
    fn a_file_with_any_name_is_left_as_it_is() {
        let _one = ONE_AT_A_TIME.lock();
        let base = base();
        for name in [".sent", ".Sent", ".x.1.acorn-part", "a.sent"] {
            let copy = LocalCopy::new(&base, name).unwrap();
            std::fs::write(&copy.file, "from the server").unwrap();
            std::thread::sleep(CLOCK_STEP);
            copy.set_sent(look_at(&copy.file));
            let content = || std::fs::read_to_string(&copy.file).unwrap();
            assert_eq!(content(), "from the server", "{name}");
            std::fs::write(&copy.file, "my work, unsent").unwrap();
            assert_eq!(copy.close().as_ref(), Some(&copy.file), "{name}");
            let path = copy.file.display().to_string();
            assert!(unsent(&base).iter().any(|c| c.path == path), "{name}");
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    /// Review R6: the connection ends, the vault is locked or the app quits before a save was sent.
    #[test]
    fn unsent_work_is_never_deleted() {
        let _one = ONE_AT_A_TIME.lock();
        let base = base();
        let copy = sent_copy(&base);
        std::fs::write(&copy.file, "my work, unsent").unwrap();
        assert_eq!(copy.close().as_ref(), Some(&copy.file));
        assert_eq!(
            std::fs::read_to_string(&copy.file).unwrap(),
            "my work, unsent"
        );

        let (unsent_copy, sent, replacing) = (sent_copy(&base), sent_copy(&base), sent_copy(&base));
        std::fs::write(&unsent_copy.file, "more work, unsent").unwrap();
        std::fs::rename(&replacing.file, replacing.folder.join("app.conf~")).unwrap();
        delete_copies();
        assert!(unsent_copy.file.exists() && !sent.folder.exists() && replacing.folder.exists());

        // The next start leaves it alone too, however old it is.
        let long_ago = SystemTime::now() - 3 * KEEP_AFTER_CRASH;
        let age = |file: &Path| {
            let file = std::fs::File::options().write(true).open(file).unwrap();
            file.set_modified(long_ago).unwrap();
        };
        age(&unsent_copy.file);
        let crashed = sent_copy(&base);
        age(&crashed.file);
        crashed.set_sent(look_at(&crashed.file));
        // After a crash, nothing knows it as open any more.
        let forget = |copy: &LocalCopy| {
            let mut open = OPEN_COPIES.lock().unwrap();
            open.retain(|c| c.folder != copy.folder);
            copy.note.unlock().unwrap();
        };
        forget(&crashed);
        let running = sent_copy(&base);
        delete_old_copies(&base);
        assert!(unsent_copy.file.exists() && !crashed.folder.exists() && running.file.exists());

        // It is listed until it is discarded. Nothing else can be named.
        let half = LocalCopy::new(&base, "x").unwrap();
        std::fs::write(half.folder.join(".x.1.acorn-part"), "ha").unwrap();
        forget(&half);
        let outside = std::env::temp_dir().join(format!("acorn-outside-{}", Uuid::now_v7()));
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("mine"), "precious").unwrap();
        let link = Uuid::now_v7().to_string();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, base.join(&link)).unwrap();
        let listed = || -> Vec<_> { unsent(&base).into_iter().map(|c| c.path).collect() };
        // `running` was sent, `half` is no work, the link isn't ours.
        assert!(listed().contains(&unsent_copy.file.display().to_string()) && listed().len() == 2);
        let id = |c: &LocalCopy| c.folder.file_name().unwrap().display().to_string();
        for bad in ["../..", "", "/etc", link.as_str(), id(&running).as_str()] {
            assert!(discard(&base, bad).is_err(), "{bad}");
        }
        // The same for one that another Acorn is editing. Only the lock tells.
        let elsewhere = sent_copy(&base);
        std::fs::write(&elsewhere.file, "typing").unwrap();
        OPEN_COPIES
            .lock()
            .unwrap()
            .retain(|c| c.folder != elsewhere.folder);
        assert!(listed().len() == 2 && discard(&base, &id(&elsewhere)).is_err());
        elsewhere.note.unlock().unwrap();
        assert_eq!(listed().len(), 3);

        // A second file, saved after the one that was sent. Older ones are backups.
        let beside = sent_copy(&base);
        forget(&beside);
        let second = beside.folder.join("second");
        std::fs::write(&second, "mine").unwrap();
        age(&second);
        assert_eq!(listed().len(), 3);
        let later = SystemTime::now() + Duration::from_secs(5);
        let file = std::fs::File::options().write(true).open(&second).unwrap();
        file.set_modified(later).unwrap();
        assert!(listed().contains(&second.display().to_string()));

        discard(&base, &id(&unsent_copy)).unwrap();
        assert!(!note_of(&unsent_copy.folder).exists());
        assert!(!unsent_copy.folder.exists() && running.file.exists());
        assert!(outside.join("mine").exists());
        std::fs::remove_dir_all(outside).unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }
}
