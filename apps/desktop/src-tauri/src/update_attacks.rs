//! Plays the attacks on an update against the real check of the plugin, with a server and keys
//! made here.
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use blake2::{Blake2b512, Digest as _};
use ed25519_dalek::{Signer as _, SigningKey};
use serde_json::{Value, json};
use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

use super::*;

const NEW: &str = "99.1.0";

/// A key, as `minisign -G` makes one, and what `minisign -S` writes with it.
struct Maintainer(SigningKey);

impl Maintainer {
    fn ours() -> Self {
        Self(SigningKey::from_bytes(&[7; 32]))
    }

    fn stranger() -> Self {
        Self(SigningKey::from_bytes(&[8; 32]))
    }

    fn public(&self) -> String {
        let key = [b"Ed12345678", self.0.verifying_key().as_bytes().as_slice()].concat();
        format!("untrusted comment: a key\n{}\n", STANDARD.encode(key))
    }

    fn sign(&self, file: &[u8], comment: &str) -> String {
        let signature = self.0.sign(&Blake2b512::digest(file)).to_bytes();
        let all = self.0.sign(&[&signature, comment.as_bytes()].concat());
        STANDARD.encode(format!(
            "untrusted comment: x\n{}\ntrusted comment: {comment}\n{}\n",
            STANDARD.encode([b"ED12345678", signature.as_slice()].concat()),
            STANDARD.encode(all.to_bytes()),
        ))
    }

    /// As `tools/sign-release.sh` does.
    fn release(&self, file: &[u8], name: &str, version: &str) -> String {
        self.sign(
            file,
            &format!("timestamp:1\tfile:{name}\tversion:{version}"),
        )
    }
}

#[derive(Clone)]
enum Answer {
    File(Vec<u8>),
    /// Says that it sends this many bytes, and sends none.
    Promise(u64),
    Endless,
    Silence,
    SentTo(String),
}

/// A web server on a free port of this computer.
struct Server {
    address: &'static str,
    answers: Arc<Mutex<HashMap<String, Answer>>>,
    asked: Arc<AtomicUsize>,
}

impl Server {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        let answers = Arc::new(Mutex::new(HashMap::new()));
        let asked = Arc::new(AtomicUsize::new(0));
        let (known, count) = (answers.clone(), asked.clone());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                let known = known.clone();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        request.push(stream.read_u8().await?);
                    }
                    let request = String::from_utf8_lossy(&request).into_owned();
                    let path = request.split(' ').nth(1).unwrap_or_default();
                    let answer = known.lock().unwrap().get(path).cloned();
                    let head = |rest: String| format!("HTTP/1.1 {rest}\r\n\r\n");
                    match answer {
                        None => {
                            let none = head("404 Not Found\r\nContent-Length: 0".into());
                            stream.write_all(none.as_bytes()).await?;
                        }
                        Some(Answer::File(file)) => {
                            let ok = head(format!("200 OK\r\nContent-Length: {}", file.len()));
                            stream.write_all(ok.as_bytes()).await?;
                            stream.write_all(&file).await?;
                        }
                        Some(Answer::Promise(bytes)) => {
                            let ok = head(format!("200 OK\r\nContent-Length: {bytes}"));
                            stream.write_all(ok.as_bytes()).await?;
                            std::future::pending::<()>().await;
                        }
                        Some(Answer::Endless) => {
                            stream.write_all(head("200 OK".into()).as_bytes()).await?;
                            // Ends when the other side hangs up.
                            loop {
                                stream.write_all(&[b' '; 4096]).await?;
                            }
                        }
                        Some(Answer::Silence) => std::future::pending().await,
                        Some(Answer::SentTo(url)) => {
                            let to = format!("302 Found\r\nLocation: {url}\r\nContent-Length: 0");
                            stream.write_all(head(to).as_bytes()).await?;
                        }
                    }
                    std::io::Result::Ok(())
                });
            }
        });
        Self {
            address: Box::leak(address.into_boxed_str()),
            answers,
            asked,
        }
    }

    fn put(&self, path: &str, answer: Answer) {
        self.answers.lock().unwrap().insert(path.into(), answer);
    }

    /// Like ours, except for the address, and limits that a test can reach.
    fn source(&self) -> Source {
        Source {
            list: Box::leak(format!("{}latest.json", self.address).into_boxed_str()),
            files: Box::leak(format!("{}files/", self.address).into_boxed_str()),
            https_only: false,
            most_list: 16 * 1024,
            most_file: 64 * 1024,
            ..GITHUB
        }
    }
}

/// The name that a file for this computer has.
fn name(version: &str) -> String {
    let end = ["_amd64.AppImage", "_aarch64.AppImage", "_x64-setup.exe"];
    let end = end.into_iter().find(|e| fits_here(e));
    format!("Acorn.SSH_{version}{}", end.unwrap_or(".app.tar.gz"))
}

/// What the plugin takes for a program of this system.
fn program(text: &str) -> Vec<u8> {
    let mut file = b"\x7fELF".to_vec();
    file.resize(64, 0);
    file.extend_from_slice(text.as_bytes());
    file
}

/// An installed Acorn that trusts `Maintainer::ours`, and a server with one update.
struct Scene {
    app: tauri::App<MockRuntime>,
    server: Server,
    updates: Updates,
    folder: PathBuf,
    list: Value,
    file: Vec<u8>,
}

impl Scene {
    async fn new(signature: String, file: Vec<u8>) -> Self {
        let server = Server::start().await;
        let path = format!("v{NEW}/{}", name(NEW));
        server.put(&format!("/files/{path}"), Answer::File(file.clone()));
        let target = tauri_plugin_updater::target().unwrap();
        let url = format!("{}files/{path}", server.address);
        let list = json!({
            "version": NEW,
            "platforms": { target: { "url": url, "signature": signature } },
        });
        let folder = std::env::temp_dir().join(format!("acorn-update-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("acorn"), "the old one").unwrap();
        let mut context = mock_context(noop_assets());
        let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        context.config_mut().plugins = serde_json::from_value(config["plugins"].clone()).unwrap();
        let app = mock_builder()
            .plugin(with_key(&Maintainer::ours().public()))
            .build(context)
            .unwrap();
        let scene = Self {
            updates: Updates::from(server.source()),
            app,
            server,
            folder,
            list,
            file,
        };
        scene.publish(&scene.list);
        scene
    }

    /// One that is as it should be.
    async fn good() -> Self {
        let file = program("the new one");
        Self::new(Maintainer::ours().release(&file, &name(NEW), NEW), file).await
    }

    fn publish(&self, list: &Value) {
        let file = Answer::File(list.to_string().into_bytes());
        self.server.put("/latest.json", file);
    }

    fn set(&mut self, key: &str, value: &str) {
        for (_, entry) in self.list["platforms"].as_object_mut().unwrap() {
            entry[key] = value.into();
        }
        self.publish(&self.list);
    }

    async fn look(&self) -> Result<Option<String>, String> {
        let place = self.folder.join("acorn");
        let updater = self.app.updater_builder().executable_path(place);
        self.updates.look(updater).await
    }

    async fn download(&self) -> Result<bool, String> {
        self.updates.download(|_, _| {}).await
    }

    fn installed(&self) -> Vec<u8> {
        std::fs::read(self.folder.join("acorn")).unwrap()
    }

    /// The update is announced, and then nothing of it is kept or installed. `reason` is what the
    /// plugin says about the file, if it finds anything wrong.
    async fn is_refused(&self, reason: Option<&str>) {
        assert_eq!(self.look().await, Ok(Some(NEW.to_owned())));
        let said = self.updates.offered().unwrap().verify(&self.file).err();
        let said = said.map(|e| e.to_string());
        match reason {
            Some(reason) => assert!(said.unwrap().contains(reason)),
            None => assert_eq!(said, None),
        }
        assert_eq!(self.download().await, Err(NOT_SIGNED.to_owned()));
        assert!(self.updates.install().await.is_err());
        assert_eq!(self.installed(), b"the old one");
    }

    /// It isn't even announced, and no file is asked for.
    async fn is_ignored(&self) {
        let seen = self.server.asked.load(Ordering::SeqCst);
        assert_eq!(self.look().await, Err(ODD_LIST.to_owned()));
        assert!(self.download().await.is_err());
        assert_eq!(self.server.asked.load(Ordering::SeqCst), seen + 1);
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[tokio::test]
async fn an_update_that_the_maintainers_signed_is_taken() {
    let scene = Scene::good().await;
    assert!(scene.download().await.is_err(), "nobody looked yet");
    assert_eq!(scene.look().await, Ok(Some(NEW.to_owned())));
    assert!(scene.updates.install().await.is_err(), "nothing is here");
    let mut told = Vec::new();
    let done = scene.updates.download(|d, t| told.push((d, t))).await;
    assert_eq!(done, Ok(true));
    let size = program("the new one").len() as u64;
    assert_eq!(told.last(), Some(&(size, Some(size))));
    assert_eq!(scene.installed(), b"the old one", "only when asked");
    // Installing differs per system. Here it replaces one file.
    if cfg!(target_os = "linux") {
        assert_eq!(scene.updates.install().await, Ok(()));
        assert_eq!(scene.installed(), program("the new one"));
        assert!(scene.updates.install().await.is_err(), "only once");
    }
}

#[tokio::test]
async fn a_file_signed_with_another_key_is_refused() {
    let file = program("evil");
    let signature = Maintainer::stranger().release(&file, &name(NEW), NEW);
    let scene = Scene::new(signature, file).await;
    scene
        .is_refused(Some("signature verification failed"))
        .await;
}

#[tokio::test]
async fn a_changed_file_is_refused() {
    let signature = Maintainer::ours().release(&program("the new one"), &name(NEW), NEW);
    let scene = Scene::new(signature, program("the new 0ne")).await;
    scene
        .is_refused(Some("signature verification failed"))
        .await;
}

#[tokio::test]
async fn an_old_version_offered_as_new_is_refused() {
    let file = program("old, with known holes");
    let signature = Maintainer::ours().release(&file, &name(NEW), "0.0.1");
    let scene = Scene::new(signature, file).await;
    scene.is_refused(Some("was signed for version 0.0.1")).await;
}

#[tokio::test]
async fn a_signature_without_a_version_is_refused() {
    let file = program("signed for something else");
    let signature = Maintainer::ours().sign(&file, &format!("timestamp:1\tfile:{}", name(NEW)));
    let scene = Scene::new(signature, file).await;
    scene.is_refused(Some("does not specify the version")).await;
}

#[tokio::test]
async fn another_version_written_into_a_signature_is_refused() {
    let file = program("old, with known holes");
    let old = Maintainer::ours().release(&file, &name(NEW), "0.0.1");
    let text = String::from_utf8(STANDARD.decode(old).unwrap()).unwrap();
    let forged = text.replace("version:0.0.1", &format!("version:{NEW}"));
    assert_ne!(text, forged);
    let scene = Scene::new(STANDARD.encode(forged), file).await;
    scene
        .is_refused(Some("signature verification failed"))
        .await;
}

#[tokio::test]
async fn a_signed_file_for_another_computer_is_refused() {
    let file = program("for another processor");
    let signature = Maintainer::ours().release(&file, "Acorn.SSH_99.1.0_riscv64.AppImage", NEW);
    let scene = Scene::new(signature, file).await;
    scene.is_refused(None).await;
}

#[tokio::test]
async fn an_endless_file_is_cut_off() {
    let scene = Scene::good().await;
    let path = format!("/files/v{NEW}/{}", name(NEW));
    scene.server.put(&path, Answer::Endless);
    scene.look().await.unwrap();
    let mut most = 0;
    let done = scene.updates.download(|d, _| most = d).await;
    assert!(done.unwrap_err().contains("larger"));
    assert!(most <= scene.updates.source.most_file as u64);
    assert_eq!(scene.installed(), b"the old one");
}

#[tokio::test]
async fn a_file_that_says_it_is_huge_is_not_even_begun() {
    let scene = Scene::good().await;
    let path = format!("/files/v{NEW}/{}", name(NEW));
    scene.server.put(&path, Answer::Promise(u64::MAX / 2));
    scene.look().await.unwrap();
    assert!(scene.download().await.unwrap_err().contains("larger"));
}

#[tokio::test]
async fn an_endless_list_is_cut_off() {
    let scene = Scene::good().await;
    scene.server.put("/latest.json", Answer::Endless);
    assert!(scene.look().await.unwrap_err().contains("larger"));
}

/// The clock of the test jumps ahead whenever everybody waits, so this takes no time.
#[tokio::test]
async fn a_server_that_never_answers_is_given_up() {
    let scene = Scene::good().await;
    scene.server.put("/latest.json", Answer::Silence);
    tokio::time::pause();
    assert_eq!(scene.look().await, Err(UNREACHABLE.to_owned()));
}

#[tokio::test]
async fn nothing_is_followed_to_a_place_without_encryption() {
    let scene = Scene::good().await;
    let trap = Server::start().await;
    let to = Answer::SentTo(format!("{}latest.json", trap.address));
    scene.server.put("/latest.json", to.clone());
    assert_eq!(scene.look().await, Err(UNREACHABLE.to_owned()));

    scene.publish(&scene.list);
    let path = format!("/files/v{NEW}/{}", name(NEW));
    scene.server.put(&path, to);
    assert_eq!(scene.look().await, Ok(Some(NEW.to_owned())));
    assert_eq!(scene.download().await, Err(UNREACHABLE.to_owned()));
    assert_eq!(trap.asked.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn our_own_source_refuses_addresses_without_encryption() {
    let server = Server::start().await;
    let url = Url::parse(server.address).unwrap();
    let got = GITHUB.get(url, 10, GITHUB.time_list, |_, _| {}).await;
    assert_eq!(got, Err(UNREACHABLE.to_owned()));
    assert_eq!(server.asked.load(Ordering::SeqCst), 0);
    for address in [GITHUB.list, GITHUB.files] {
        assert!(address.starts_with("https://github.com/marinohq/acorn/releases/"));
    }
}

#[tokio::test]
async fn files_come_only_from_our_releases() {
    let mut scene = Scene::good().await;
    let (at, file) = (scene.server.address, name(NEW));
    for url in [
        format!("https://evil.example/files/v{NEW}/{file}"),
        format!("http://evil@{}files/v{NEW}/{file}", &at["http://".len()..]),
        format!("{at}files/v{NEW}/../../evil/{file}"),
        format!("{at}files/v{NEW}/%2e%2e/%2e%2e/evil/{file}"),
        format!("{at}files/v0.0.1/{file}"),
        format!("{at}files/v{NEW}/{file}?to=evil"),
        format!("{at}files/v{NEW}/Acorn.SSH_{NEW}_riscv64.AppImage"),
        "file:///etc/passwd".to_owned(),
    ] {
        scene.set("url", &url);
        scene.is_ignored().await;
    }
}

#[tokio::test]
async fn a_version_is_no_place_for_a_message() {
    let mut scene = Scene::good().await;
    for version in ["99.1.0-call-555-0100", "99.1.0+evil.example", "<b>99</b>"] {
        let url = format!("{}files/v{version}/{}", scene.server.address, name(NEW));
        scene.list["version"] = version.into();
        scene.set("url", &url);
        scene.is_ignored().await;
    }
}

#[tokio::test]
async fn the_same_and_older_versions_are_no_update() {
    let mut scene = Scene::good().await;
    let own = scene.app.package_info().version.to_string();
    for version in [own.as_str(), "0.0.0", "0.0.0-beta"] {
        scene.list["version"] = version.into();
        scene.publish(&scene.list);
        assert_eq!(scene.look().await, Ok(None), "{version}");
        assert!(scene.download().await.is_err());
    }
}

#[tokio::test]
async fn nonsense_instead_of_a_list_is_no_update() {
    let scene = Scene::good().await;
    for nonsense in ["", "<html>", "[]", "{}", r#"{"version": 9}"#] {
        scene
            .server
            .put("/latest.json", Answer::File(nonsense.into()));
        assert_eq!(scene.look().await, Err(ODD_LIST.to_owned()), "{nonsense}");
    }
    scene.publish(&json!({ "version": NEW, "platforms": {} }));
    assert!(scene.look().await.unwrap_err().contains("this computer"));
}

/// As long as no release has a list.
#[tokio::test]
async fn a_missing_list_is_no_update() {
    let scene = Scene::good().await;
    scene.server.answers.lock().unwrap().clear();
    assert_eq!(scene.look().await, Err(NOT_THERE.to_owned()));
}

/// What was offered before doesn't stay when the next answer is another one.
#[tokio::test]
async fn looking_again_forgets_the_last_offer() {
    let scene = Scene::good().await;
    scene.look().await.unwrap();
    scene.publish(&json!([]));
    assert!(scene.look().await.is_err());
    assert!(scene.download().await.is_err());
}

#[tokio::test]
async fn the_user_can_stop_a_download() {
    let scene = Scene::good().await;
    let path = format!("/files/v{NEW}/{}", name(NEW));
    scene.server.put(&path, Answer::Promise(1000));
    scene.look().await.unwrap();
    let asked = scene.server.asked.load(Ordering::SeqCst);
    let (done, ()) = tokio::join!(scene.download(), async {
        while scene.server.asked.load(Ordering::SeqCst) == asked {
            tokio::task::yield_now().await;
        }
        assert_eq!(scene.look().await, Err(BUSY.to_owned()));
        scene.updates.stops.send_modify(|n| *n += 1);
    });
    assert_eq!(done, Ok(false));
    assert!(scene.updates.install().await.is_err());
    // And begin again.
    let file = Answer::File(program("the new one"));
    scene.server.put(&path, file);
    assert_eq!(scene.download().await, Ok(true));
}

#[test]
fn only_what_can_replace_itself_does() {
    use BundleType::{App, AppImage, Deb, Nsis, Rpm};
    let bare = Path::new("/home/me/acorn/target/debug/acorn");
    let bundle = Path::new("/Applications/Acorn SSH.app/Contents/MacOS/acorn");
    for (kind, appimage, program, way) in [
        (Some(AppImage), true, bare, UpdateWay::Itself),
        // Unpacked by somebody, or started from a program that is an AppImage.
        (Some(AppImage), false, bare, UpdateWay::ByHand),
        (Some(Deb), true, bare, UpdateWay::ByHand),
        (Some(Rpm), false, bare, UpdateWay::ByHand),
        (None, true, bare, UpdateWay::ByHand),
        (Some(Nsis), false, bare, UpdateWay::Itself),
        (Some(App), false, bundle, UpdateWay::Itself),
        (Some(App), false, bare, UpdateWay::ByHand),
    ] {
        let chosen = |key| UpdateWay::choose(key, kind.as_ref(), appimage, program);
        assert_eq!(chosen(true), way, "{}", program.display());
        assert_eq!(chosen(false), UpdateWay::Never);
    }
}

/// Cargo doesn't notice a key that came after the last build.
#[test]
fn this_build_has_the_key() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("update.pub");
    assert_eq!(
        KEY.map(str::to_owned),
        std::fs::read_to_string(file).ok(),
        "run: cargo clean -p desktop"
    );
}

#[test]
fn the_settings_of_the_plugin_are_strict() {
    let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    let ours = json!({
        "endpoints": [GITHUB.list],
        "pubkey": "",
        "requireSignedVersion": true,
        "allowDowngrades": false,
    });
    assert_eq!(config["plugins"]["updater"], ours);
}

/// The plugin brings commands that the page could call, with a server of its choice.
#[test]
fn the_page_can_not_use_the_commands_of_the_plugin() {
    let app = mock_builder()
        .plugin(with_key(&Maintainer::ours().public()))
        .invoke_handler(tauri::generate_handler![crate::crash_note])
        .build(crate::context())
        .unwrap();
    let window = tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
        .unwrap();
    let call = |command: &str| {
        let url = if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        let request = tauri::webview::InvokeRequest {
            cmd: command.to_owned(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: url.parse().unwrap(),
            body: tauri::ipc::InvokeBody::default(),
            headers: tauri::http::HeaderMap::default(),
            invoke_key: tauri::test::INVOKE_KEY.to_owned(),
        };
        tauri::test::get_ipc_response(&window, request)
    };
    for command in ["check", "download", "install", "download_and_install"] {
        let answer = call(&format!("plugin:updater|{command}")).unwrap_err();
        assert!(answer.to_string().contains("not allowed"), "{answer}");
    }
    assert!(call("crash_note").is_ok(), "our own work");
}

/// Made with minisign 0.11, as tools/sign-release.sh calls it. The other tests sign by themselves,
/// so they alone wouldn't notice if both sides misread the format in the same way.
#[test]
fn a_signature_of_the_real_program_is_read() {
    const KEY: &str = "untrusted comment: minisign public key 606C811CB2EADF96\nRWSW3+qyHIFsYCg/MER65jCQi0I8EGX8k3WhudKJ/YlrvX6LKUSOYIcQ";
    const SIGNATURE: &str = "untrusted comment: signature from minisign secret key\nRUSW3+qyHIFsYNwrrAzdNka1QFqHGcPsxGtXEs0FYSTqoN5PjL5j+HhjOG/nQ/Wyw47H7BHFVS0yGU2KgEFS6H4wXUtNwwJbSA4=\ntrusted comment: timestamp:1\tfile:Acorn.SSH_1.2.3_amd64.AppImage\tversion:1.2.3\ncrFe9KGq6D2UpIjC/rKjI8ECwqqcQOuwmvFFJJQejenhTQTpg+xz/NtU9x1Bbfb2z/rWHqbcTMJdpgPtpHgMBQ==";
    const FILE: &[u8] = b"not a program, only a file to sign\n";
    let key = minisign_verify::PublicKey::decode(KEY).unwrap();
    let signature = minisign_verify::Signature::decode(SIGNATURE).unwrap();
    key.verify(FILE, &signature, false).unwrap();
    assert!(key.verify(b"changed", &signature, false).is_err());
    assert_eq!(
        signed_name(&STANDARD.encode(SIGNATURE)).as_deref(),
        Some("Acorn.SSH_1.2.3_amd64.AppImage")
    );
    assert!(signature.trusted_comment().ends_with("\tversion:1.2.3"));
}
