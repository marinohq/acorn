//! Uploads and downloads against a server inside the test: one that can't rename over a file,
//! has files of somebody else, or breaks off in the middle.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use russh_sftp::protocol::{
    Attrs, Data, File as NamedFile, FileAttributes, Handle, Name, OpenFlags, Packet, SftpHandle,
    Status, StatusCode, Version,
};
use russh_sftp::server::Handler;

use super::{SftpClient, SftpError};

const FILE: &str = "/etc/app.conf";
const ME: u32 = 1000;

#[derive(Clone)]
struct Stored {
    bytes: Vec<u8>,
    mode: u32,
    uid: u32,
}

#[derive(Default)]
struct Disk {
    files: BTreeMap<String, Stored>,
    /// `posix-rename@openssh.com`, which replaces a file at once.
    can_replace: bool,
    /// Files may be given to somebody else.
    root: bool,
    /// The folder takes no new files.
    closed_folder: bool,
    /// Bytes it still accepts.
    room: usize,
    /// Files whose rename fails.
    stuck: bool,
    /// The next request of this kind is carried out, but answered late or never.
    stall: Option<(Request, Answer)>,
    /// Every folder holds this many folders, for ever.
    folders: usize,
    /// Says that files are empty.
    lies: bool,
    listed: bool,
    /// Names every folder lists, whatever is in `files`.
    names: Vec<String>,
    /// A listing never ends.
    endless: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Request {
    Create,
    Rename,
    Remove,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Answer {
    Late,
    Never,
}

struct Server(Arc<Mutex<Disk>>);

fn done(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: String::new(),
    }
}

fn attrs(f: &Stored) -> FileAttributes {
    FileAttributes {
        size: Some(f.bytes.len() as u64),
        uid: Some(f.uid),
        gid: Some(f.uid),
        permissions: Some(0o100_000 | f.mode),
        ..FileAttributes::empty()
    }
}

fn folder() -> FileAttributes {
    FileAttributes {
        permissions: Some(0o040_755),
        ..FileAttributes::empty()
    }
}

/// Handles are paths.
fn path_of(handle: &SftpHandle) -> String {
    String::from_utf8(handle.as_bytes().to_vec()).unwrap()
}

impl Server {
    async fn stall(&self, at: Request) {
        let answer = {
            let mut disk = self.0.lock().unwrap();
            disk.stall.take_if(|(r, _)| *r == at).map(|(_, a)| a)
        };
        match answer {
            Some(Answer::Late) => tokio::time::sleep(std::time::Duration::from_millis(1500)).await,
            Some(Answer::Never) => std::future::pending().await,
            None => {}
        }
    }

    fn move_file(&self, from: &str, to: String, replace: bool) -> Result<(), StatusCode> {
        let mut disk = self.0.lock().unwrap();
        if disk.stuck || (!replace && disk.files.contains_key(&to)) {
            return Err(StatusCode::Failure);
        }
        let file = disk.files.remove(from).ok_or(StatusCode::NoSuchFile)?;
        disk.files.insert(to, file);
        Ok(())
    }

    fn set(&self, path: &str, attrs: &FileAttributes) -> Result<(), StatusCode> {
        let mut disk = self.0.lock().unwrap();
        let root = disk.root;
        let file = disk.files.get_mut(path).ok_or(StatusCode::NoSuchFile)?;
        if let Some(uid) = attrs.uid.filter(|uid| *uid != file.uid) {
            if !root {
                return Err(StatusCode::PermissionDenied);
            }
            file.uid = uid;
        }
        if let Some(mode) = attrs.permissions {
            file.mode = mode & 0o7777;
        }
        Ok(())
    }

    fn look(&self, path: &str) -> Result<FileAttributes, StatusCode> {
        let disk = self.0.lock().unwrap();
        if disk.folders > 0 {
            return Ok(folder());
        }
        if disk.lies {
            return Ok(FileAttributes {
                size: Some(0),
                ..attrs(&disk.files[path])
            });
        }
        disk.files
            .get(path)
            .map(attrs)
            .ok_or(StatusCode::NoSuchFile)
    }
}

impl Handler for Server {
    type Error = StatusCode;

    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn init(
        &mut self,
        _: u32,
        _: std::collections::HashMap<String, String>,
    ) -> Result<Version, StatusCode> {
        let mut version = Version::new();
        if self.0.lock().unwrap().can_replace {
            version
                .extensions
                .insert("posix-rename@openssh.com".into(), "1".into());
        }
        Ok(version)
    }

    async fn open(
        &mut self,
        id: u32,
        path: String,
        flags: OpenFlags,
        attrs: FileAttributes,
    ) -> Result<Handle, StatusCode> {
        if flags.contains(OpenFlags::CREATE) {
            self.stall(Request::Create).await;
        }
        let mut disk = self.0.lock().unwrap();
        let exists = disk.files.contains_key(&path);
        if !exists && !flags.contains(OpenFlags::CREATE) {
            return Err(StatusCode::NoSuchFile);
        }
        if (exists && flags.contains(OpenFlags::EXCLUDE)) || (!exists && disk.closed_folder) {
            return Err(StatusCode::PermissionDenied);
        }
        let file = disk.files.entry(path.clone()).or_insert(Stored {
            bytes: Vec::new(),
            mode: attrs.permissions.unwrap_or(0o644) & 0o755,
            uid: ME,
        });
        if flags.contains(OpenFlags::WRITE) && file.mode & 0o222 == 0 {
            return Err(StatusCode::PermissionDenied);
        }
        if flags.contains(OpenFlags::TRUNCATE) {
            file.bytes.clear();
        }
        Ok(Handle {
            id,
            handle: path.into(),
        })
    }

    async fn close(&mut self, id: u32, _: SftpHandle) -> Result<Status, StatusCode> {
        Ok(done(id))
    }

    async fn read(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        len: u32,
    ) -> Result<Data, StatusCode> {
        let mut disk = self.0.lock().unwrap();
        disk.room = disk
            .room
            .checked_sub(len as usize)
            .ok_or(StatusCode::Failure)?;
        let bytes = &disk.files[&path_of(&handle)].bytes;
        let from = bytes.len().min(offset as usize);
        let to = bytes.len().min(from + len as usize);
        if from == to {
            return Err(StatusCode::Eof);
        }
        Ok(Data {
            id,
            data: bytes[from..to].to_vec(),
        })
    }

    async fn write(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, StatusCode> {
        let mut disk = self.0.lock().unwrap();
        disk.room = disk
            .room
            .checked_sub(data.len())
            .ok_or(StatusCode::Failure)?;
        let bytes = &mut disk.files.get_mut(&path_of(&handle)).unwrap().bytes;
        let end = offset as usize + data.len();
        bytes.resize(bytes.len().max(end), 0);
        bytes[offset as usize..end].copy_from_slice(&data);
        Ok(done(id))
    }

    async fn stat(&mut self, id: u32, path: String) -> Result<Attrs, StatusCode> {
        let attrs = self.look(&path)?;
        Ok(Attrs { id, attrs })
    }

    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, StatusCode> {
        self.stat(id, path).await
    }

    async fn fstat(&mut self, id: u32, handle: SftpHandle) -> Result<Attrs, StatusCode> {
        let attrs = self.look(&path_of(&handle))?;
        Ok(Attrs { id, attrs })
    }

    async fn setstat(
        &mut self,
        id: u32,
        path: String,
        attrs: FileAttributes,
    ) -> Result<Status, StatusCode> {
        self.set(&path, &attrs).map(|()| done(id))
    }

    async fn fsetstat(
        &mut self,
        id: u32,
        handle: SftpHandle,
        attrs: FileAttributes,
    ) -> Result<Status, StatusCode> {
        self.set(&path_of(&handle), &attrs).map(|()| done(id))
    }

    async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, StatusCode> {
        self.0.lock().unwrap().listed = false;
        Ok(Handle {
            id,
            handle: path.into(),
        })
    }

    async fn readdir(&mut self, id: u32, _: SftpHandle) -> Result<Name, StatusCode> {
        let mut disk = self.0.lock().unwrap();
        if std::mem::replace(&mut disk.listed, true) && !disk.endless {
            return Err(StatusCode::Eof);
        }
        let file = |name: &String| NamedFile::new(name.clone(), FileAttributes::empty());
        let files = (0..disk.folders)
            .map(|n| NamedFile::new(format!("d{n}"), folder()))
            .chain(disk.names.iter().map(file))
            .collect();
        Ok(Name { id, files })
    }

    async fn mkdir(&mut self, id: u32, _: String, _: FileAttributes) -> Result<Status, StatusCode> {
        Ok(done(id))
    }

    async fn realpath(&mut self, id: u32, path: String) -> Result<Name, StatusCode> {
        Ok(Name {
            id,
            files: vec![NamedFile::dummy(path)],
        })
    }

    async fn remove(&mut self, id: u32, path: String) -> Result<Status, StatusCode> {
        let gone = self.0.lock().unwrap().files.remove(&path);
        self.stall(Request::Remove).await;
        gone.map(|_| done(id)).ok_or(StatusCode::NoSuchFile)
    }

    async fn rename(&mut self, id: u32, from: String, to: String) -> Result<Status, StatusCode> {
        let moved = self.move_file(&from, to, false);
        self.stall(Request::Rename).await;
        moved.map(|()| done(id))
    }

    async fn extended(&mut self, id: u32, _: String, data: Vec<u8>) -> Result<Packet, StatusCode> {
        let text = |at: usize| {
            let len = u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize;
            String::from_utf8(data[at + 4..at + 4 + len].to_vec()).unwrap()
        };
        let from = text(0);
        let to = text(4 + from.len());
        let moved = self.move_file(&from, to, true);
        self.stall(Request::Rename).await;
        moved.map(|()| Packet::Status(done(id)))
    }
}

fn disk(bytes: &str, mode: u32, uid: u32) -> Disk {
    let file = Stored {
        bytes: bytes.into(),
        mode,
        uid,
    };
    Disk {
        files: [(FILE.to_owned(), file)].into(),
        can_replace: true,
        room: usize::MAX,
        ..Disk::default()
    }
}

async fn connect(disk: Disk) -> (SftpClient, Arc<Mutex<Disk>>) {
    let disk = Arc::new(Mutex::new(disk));
    let (ours, theirs) = tokio::io::duplex(1 << 20);
    russh_sftp::server::run(theirs, Server(Arc::clone(&disk))).await;
    (SftpClient::over(ours).await.unwrap(), disk)
}

fn local(content: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("app.conf");
    std::fs::write(&file, content).unwrap();
    (dir, file)
}

async fn upload(sftp: &SftpClient, file: &Path) -> Result<u64, SftpError> {
    sftp.upload_file(file, FILE, &AtomicBool::new(false), |_, _| {})
        .await
}

fn content(disk: &Mutex<Disk>) -> Vec<(String, String, u32, u32)> {
    let disk = disk.lock().unwrap();
    disk.files
        .iter()
        .map(|(p, f)| {
            let text = String::from_utf8_lossy(&f.bytes).into_owned();
            (p.clone(), text, f.mode, f.uid)
        })
        .collect()
}

fn only(text: &str, mode: u32, uid: u32) -> Vec<(String, String, u32, u32)> {
    vec![(FILE.to_owned(), text.to_owned(), mode, uid)]
}

#[tokio::test]
async fn a_new_file_takes_a_free_name_and_is_private() {
    let (sftp, disk) = connect(Disk {
        room: 1_000,
        ..Disk::default()
    })
    .await;
    let put = |name: &'static str, text: &'static str| sftp.put_new("/tmp/", name, text.as_bytes());
    assert_eq!(put("a.png", "one").await.unwrap(), "/tmp/a.png");
    assert_eq!(put("a.png", "two").await.unwrap(), "/tmp/a (2).png");
    assert_eq!(put("a.png", "three").await.unwrap(), "/tmp/a (3).png");
    assert_eq!(put(".env", "x").await.unwrap(), "/tmp/.env");
    assert_eq!(put(".env", "y").await.unwrap(), "/tmp/.env (2)");
    let all = content(&disk);
    let of = |path: &str| all.iter().find(|f| f.0 == path).unwrap().1.clone();
    assert_eq!(
        (of("/tmp/a.png"), of("/tmp/a (2).png")),
        ("one".into(), "two".into())
    );
    assert!(all.iter().all(|f| f.2 == 0o600), "{all:?}");

    for bad in ["", "..", "../x", "a/b", "a\u{1b}[2J", "a\nb"] {
        let refused = sftp.put_new("/tmp", bad, b"x").await;
        assert!(matches!(refused, Err(SftpError::BadName(_))), "{bad:?}");
    }
    // The disk is full: half a file is no file.
    let big = vec![b'x'; 5_000];
    assert!(sftp.put_new("/tmp", "big", &big).await.is_err());
    assert_eq!(content(&disk).len(), 5);
}

#[tokio::test]
async fn a_folder_that_takes_no_files_is_not_tried_again_and_again() {
    let (sftp, _) = connect(Disk {
        closed_folder: true,
        ..Disk::default()
    })
    .await;
    let refused = sftp.put_new("/etc", "a.png", b"x").await;
    assert!(matches!(refused, Err(SftpError::Protocol(_))));
}

/// Review R6.
#[tokio::test]
async fn a_line_that_drops_in_the_middle_leaves_the_servers_file_whole() {
    let (_dir, file) = local(&"new ".repeat(100_000));
    let (sftp, disk) = connect(Disk {
        room: 200_000,
        ..disk("old", 0o640, ME)
    })
    .await;
    assert!(upload(&sftp, &file).await.is_err());
    assert_eq!(content(&disk), only("old", 0o640, ME));
}

#[tokio::test]
async fn permissions_and_owner_stay_with_and_without_the_rename_extension() {
    for can_replace in [true, false] {
        let (_dir, file) = local("new");
        let (sftp, disk) = connect(Disk {
            can_replace,
            root: true,
            ..disk("old", 0o4751, 33)
        })
        .await;
        upload(&sftp, &file).await.unwrap();
        assert_eq!(content(&disk), only("new", 0o4751, 33));
    }
}

/// Not ours to give away, so it is written in place, and never without a whole copy beside it.
#[tokio::test]
async fn a_file_of_somebody_else_keeps_its_owner() {
    let (_dir, file) = local("new");
    let (sftp, disk) = connect(disk("old", 0o666, 33)).await;
    upload(&sftp, &file).await.unwrap();
    assert_eq!(content(&disk), only("new", 0o666, 33));

    disk.lock().unwrap().room = 4; // enough for the part, not for writing it twice
    std::fs::write(&file, "more").unwrap();
    let Err(SftpError::LeftBeside { part, .. }) = upload(&sftp, &file).await else {
        panic!("must say where the new content is");
    };
    let left = disk.lock().unwrap().files[&part].bytes.clone();
    assert_eq!(left, b"more");
}

#[tokio::test]
async fn a_folder_that_takes_no_new_files_is_no_obstacle() {
    let (_dir, file) = local("new");
    let (sftp, disk) = connect(Disk {
        closed_folder: true,
        ..disk("old", 0o644, ME)
    })
    .await;
    upload(&sftp, &file).await.unwrap();
    assert_eq!(content(&disk), only("new", 0o644, ME));
}

#[tokio::test]
async fn a_read_only_file_is_not_replaced() {
    let (_dir, file) = local("new");
    let (sftp, disk) = connect(disk("old", 0o444, ME)).await;
    assert!(upload(&sftp, &file).await.is_err());
    assert_eq!(content(&disk), only("old", 0o444, ME));
}

#[tokio::test]
async fn when_the_new_file_gets_stuck_its_name_is_told() {
    let (_dir, file) = local("new");
    let (sftp, disk) = connect(Disk {
        can_replace: false,
        stuck: true,
        ..disk("old", 0o644, ME)
    })
    .await;
    let Err(SftpError::LeftBeside { part, .. }) = upload(&sftp, &file).await else {
        panic!("must say where the new content is");
    };
    assert_eq!(disk.lock().unwrap().files[&part].bytes, b"new");
}

#[cfg(unix)]
#[tokio::test]
async fn a_download_keeps_private_files_private_and_what_is_here_until_it_is_whole() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o777;
    let (dir, file) = local("mine");
    let long = "x".repeat(600_000);
    let (sftp, disk) = connect(Disk {
        room: 300_000,
        ..disk(&long, 0o600, ME)
    })
    .await;
    let get = async |to: PathBuf| {
        sftp.download_file(FILE, &to, &AtomicBool::new(false), |_, _| {})
            .await
    };
    assert!(get(file.clone()).await.is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

    disk.lock().unwrap().room = usize::MAX;
    let new = dir.path().join("new");
    get(new.clone()).await.unwrap();
    assert_eq!(
        (new.metadata().unwrap().len(), mode(&new)),
        (600_000, 0o600)
    );

    // Through a link, and with the permissions the file here had.
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&file, &link).unwrap();
    get(link.clone()).await.unwrap();
    assert!(link.symlink_metadata().unwrap().is_symlink());
    assert_eq!(
        (file.metadata().unwrap().len(), mode(&file)),
        (600_000, 0o640)
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_private_file_is_private_on_the_server_too() {
    use std::os::unix::fs::PermissionsExt;

    let (_dir, file) = local("key");
    let (sftp, disk) = connect(Disk {
        files: BTreeMap::new(),
        ..disk("", 0, ME)
    })
    .await;
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    upload(&sftp, &file).await.unwrap();
    assert_eq!(content(&disk), only("key", 0o600, ME));
}

/// Review R16: after a stall the old file was removed, which was the new one by then.
#[tokio::test]
async fn a_late_answer_never_costs_the_file() {
    for (request, can_replace) in [
        (Request::Rename, true),
        (Request::Remove, false),
        (Request::Create, true),
    ] {
        let (_dir, file) = local("new");
        let (sftp, disk) = connect(Disk {
            can_replace,
            stall: Some((request, Answer::Late)),
            ..disk("old", 0o644, ME)
        })
        .await;
        sftp.inner.set_timeout(1);
        let r = upload(&sftp, &file).await;
        if request == Request::Create {
            // Nothing is known about the new file, so the old one isn't written over.
            assert!(r.is_err());
            assert_eq!(disk.lock().unwrap().files[FILE].bytes, b"old");
        } else {
            assert_eq!(r.unwrap(), 3, "{request:?}");
            assert_eq!(content(&disk), only("new", 0o644, ME), "{request:?}");
        }
    }

    // A new file, on a server without the extension.
    let (_dir, file) = local("new");
    let (sftp, disk) = connect(Disk {
        files: BTreeMap::new(),
        can_replace: false,
        stall: Some((Request::Rename, Answer::Late)),
        ..disk("", 0, ME)
    })
    .await;
    sftp.inner.set_timeout(1);
    upload(&sftp, &file).await.unwrap();
    assert_eq!(disk.lock().unwrap().files[FILE].bytes, b"new");
}

/// Renamed or refused, nobody knows. Nothing is removed, and no more is claimed than that.
#[tokio::test]
async fn a_server_that_stops_answering_loses_nothing() {
    for stuck in [false, true] {
        let (_dir, file) = local("new");
        let (sftp, disk) = connect(Disk {
            stuck,
            stall: Some((Request::Rename, Answer::Never)),
            ..disk("old", 0o644, ME)
        })
        .await;
        sftp.inner.set_timeout(1);
        let r = upload(&sftp, &file).await;
        assert!(matches!(r, Err(SftpError::Unanswered { .. })), "{r:?}");
        let files = content(&disk);
        let has = |text| files.iter().any(|(_, t, ..)| t == text);
        assert!(has("new") && (has("old") || !stuck), "{files:?}");
    }
}

/// The refusal comes, but too late: the old file and the new one are both there.
#[tokio::test]
async fn a_late_refusal_leaves_both() {
    let (_dir, file) = local("new");
    let (sftp, disk) = connect(Disk {
        stuck: true,
        stall: Some((Request::Rename, Answer::Late)),
        ..disk("old", 0o644, ME)
    })
    .await;
    sftp.inner.set_timeout(1);
    let Err(SftpError::LeftBeside { part, .. }) = upload(&sftp, &file).await else {
        panic!("must say where the new content is");
    };
    let disk = disk.lock().unwrap();
    assert_eq!(disk.files[&part].bytes, b"new");
    assert_eq!(disk.files[FILE].bytes, b"old");
}

/// S4: folders in folders without end, and one folder with too many.
#[tokio::test]
async fn a_server_that_makes_up_folders_is_stopped() {
    for folders in [1, 2_000] {
        let (sftp, _) = connect(Disk {
            folders,
            ..disk("", 0o644, ME)
        })
        .await;
        let (to, _) = connect(disk("", 0o644, ME)).await;
        let dir = tempfile::tempdir().unwrap();
        let go = AtomicBool::new(false);
        let r = sftp
            .download_path("/x", &dir.path().join("x"), &go, |_, _| {})
            .await;
        assert!(
            matches!(r, Err(SftpError::TooManyFiles)),
            "{folders}: {r:?}"
        );
        let r = sftp.copy_path_to("/x", &to, "/y", &go, |_, _| {}).await;
        assert!(
            matches!(r, Err(SftpError::TooManyFiles)),
            "{folders}: {r:?}"
        );
    }
}

/// S5
#[tokio::test]
async fn a_file_bigger_than_the_server_says_is_not_fetched() {
    let (sftp, _) = connect(Disk {
        lies: true,
        ..disk(&"x".repeat(500_000), 0o644, ME)
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("f");
    let r = sftp.download_bounded(FILE, &to, 100_000).await;
    assert!(matches!(r, Err(SftpError::TooLarge)), "{r:?}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    assert_eq!(
        sftp.download_bounded(FILE, &to, 500_000).await.unwrap(),
        500_000
    );
}

/// The page puts a listed name behind the folder the user chose, so `../.bashrc` would leave it.
#[tokio::test]
async fn a_listing_holds_only_names_that_can_be_names() {
    let names = [
        "../.bashrc",
        "/etc/passwd",
        "a/b",
        "",
        "nul\0",
        "a\\b",
        "ok.txt",
    ];
    let (sftp, _) = connect(Disk {
        names: names.map(str::to_owned).to_vec(),
        ..Disk::default()
    })
    .await;
    let listed: Vec<_> = sftp.list_dir("/srv").await.unwrap();
    let listed: Vec<_> = listed.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(listed, ["a\\b", "ok.txt"]);
}

/// The page holds all of them at once, so there is a limit far below what fits on the line.
#[tokio::test]
async fn a_folder_with_more_files_than_a_page_can_hold_is_not_listed() {
    for (count, fits) in [(2_000, true), (2_001, false)] {
        let names = (0..count).map(|n| n.to_string()).collect();
        let (sftp, _) = connect(Disk {
            names,
            ..Disk::default()
        })
        .await;
        let listed = sftp.list_dir("/srv").await;
        assert_eq!(listed.is_ok(), fits, "{count}");
        assert!(fits || matches!(listed, Err(SftpError::TooManyFiles)));
    }
}

/// Or nobody finds the file it talks about.
#[test]
fn a_file_left_beside_is_named_with_its_hidden_signs_marked() {
    let said = SftpError::LeftBeside {
        part: "a\u{200b}b.acorn-part".into(),
        reason: "full".into(),
    };
    assert!(
        said.to_string().ends_with("as a\u{fffd}b.acorn-part"),
        "{said}"
    );
}

/// A copy of a folder says that a name is bad. It must not look complete without the file.
#[tokio::test]
async fn a_folder_with_a_bad_name_is_not_copied_in_silence() {
    let (sftp, _) = connect(Disk {
        folders: 1,
        names: vec!["../.bashrc".to_owned()],
        ..Disk::default()
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("copy");
    let r = sftp
        .download_path("/srv", &to, &AtomicBool::new(false), |_, _| {})
        .await;
    assert!(matches!(r, Err(SftpError::BadName(_))), "{r:?}");
}

#[tokio::test]
async fn a_listing_without_end_is_stopped() {
    let (sftp, _) = connect(Disk {
        names: (0..200).map(|n| format!("{n:0>200}")).collect(),
        endless: true,
        ..Disk::default()
    })
    .await;
    let limit = std::time::Duration::from_secs(20);
    let r = tokio::time::timeout(limit, sftp.list_dir("/srv")).await;
    assert!(r.expect("it still reads").is_err());
}

/// A server that says who it is, and answers the first request with these bytes behind its id.
/// Then it hangs up.
async fn answering(kind: u8, answer: Vec<u8>) -> Result<SftpClient, SftpError> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let (ours, mut theirs) = tokio::io::duplex(1024 * 1024);
    tokio::spawn(async move {
        let mut request = [0; 9];
        theirs.read_exact(&mut request).await.unwrap(); // who Acorn is
        let version = [0, 0, 0, 5, 2, 0, 0, 0, 3];
        theirs.write_all(&version).await.unwrap();
        theirs.read_exact(&mut request).await.unwrap();
        let len = u32::try_from(answer.len() + 5).unwrap();
        let mut all = len.to_be_bytes().to_vec();
        all.push(kind);
        all.extend(&request[5..]);
        all.extend(answer);
        theirs.write_all(&all).await.unwrap();
    });
    SftpClient::over(ours).await
}

const STATUS: u8 = 101;

/// scp CVE-2019-6109: text from the server hid what happened, as the terminal obeyed it.
#[tokio::test]
async fn a_server_cannot_steer_the_terminal_through_its_reason() {
    let evil = format!("\x1b[2J\x1b]0;pwned\x07\u{202e}{}", "x".repeat(100_000));
    let mut answer = 4_u32.to_be_bytes().to_vec();
    for text in [evil.as_str(), "en"] {
        answer.extend(u32::try_from(text.len()).unwrap().to_be_bytes());
        answer.extend(text.as_bytes());
    }
    let sftp = answering(STATUS, answer).await.unwrap();
    let error = sftp.list_dir("/srv").await.unwrap_err().to_string();
    assert!(error.contains("pwned"));
    assert!(!error.contains(['\x1b', '\x07', '\u{202e}']), "not cleaned");
    assert!(error.len() < 2_000, "{} bytes", error.len());

    // An open file passes it on as an error of the system.
    let error = SftpError::from(std::io::Error::other(evil)).to_string();
    assert!(!error.contains(['\x1b', '\x07', '\u{202e}']), "not cleaned");
}

/// The same bytes in every run: a simple generator, started with the number of the round.
fn garbage(round: u64) -> Vec<u8> {
    let mut x = round + 1;
    let mut next = || {
        x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        x >> 33
    };
    let len = next() % 300;
    // Small numbers too, or every count and length would be far too big to be believed.
    (0..len).map(|_| (next() as u8) >> (next() % 8)).collect()
}

#[tokio::test]
async fn garbage_from_a_file_server_is_an_error_and_no_crash() {
    // The library reads in a task of its own, where a crash would go unseen. It runs on this
    // thread, like everything in this test.
    let crashes = Arc::new(AtomicUsize::new(0));
    let (count, here) = (Arc::clone(&crashes), std::thread::current().id());
    let usual = std::panic::take_hook();
    // It stays: another test can have set its own by the end.
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == here {
            count.fetch_add(1, Ordering::SeqCst);
        }
        usual(info);
    }));
    for round in 0..2_000 {
        // The kinds of answers there are, and some that don't exist.
        let kind = 100 + u8::try_from(round % 8).unwrap();
        let sftp = answering(kind, garbage(round)).await.unwrap();
        let asked = async {
            match round % 3 {
                0 => sftp.list_dir("/srv").await.map(|_| ()),
                1 => sftp.canonicalize("/srv").await.map(|_| ()),
                _ => sftp.version("/srv").await.map(|_| ()),
            }
        };
        let limit = std::time::Duration::from_secs(30);
        let ended = tokio::time::timeout(limit, asked).await;
        assert!(ended.is_ok(), "round {round} never ended");
        assert_eq!(crashes.load(Ordering::SeqCst), 0, "round {round} crashed");
    }
}
