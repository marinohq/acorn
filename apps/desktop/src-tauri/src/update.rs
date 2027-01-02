//! New versions of Acorn. We look for one only when the user asks, and take it only if the
//! maintainers signed it. `latest.json`, which names it, is not signed. Whoever controls that file
//! must not achieve more than that there is no update.

use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use reqwest::{Url, redirect};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::plugin::TauriPlugin;
use tauri::utils::config::BundleType;
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_updater::{Error, Update, UpdaterBuilder, UpdaterExt as _};
use tokio::sync::{Mutex as AsyncMutex, watch};

include!(concat!(env!("OUT_DIR"), "/update_key.rs"));

/// Where updates come from, and how much we take. Another one only in tests.
struct Source {
    list: &'static str,
    /// Every file is below this address, in a folder named after the version.
    files: &'static str,
    https_only: bool,
    most_list: usize,
    most_file: usize,
    time_list: Duration,
    time_file: Duration,
    /// Without a single byte.
    silence: Duration,
}

const GITHUB: Source = Source {
    list: "https://github.com/marinohq/acorn/releases/latest/download/latest.json",
    files: "https://github.com/marinohq/acorn/releases/download/",
    https_only: true,
    most_list: 64 * 1024,
    most_file: 200 * 1024 * 1024, // the largest is 115 MB now
    time_list: Duration::from_secs(20),
    time_file: Duration::from_secs(60 * 60),
    silence: Duration::from_secs(30),
};

const UNREACHABLE: &str = "GitHub could not be reached. Are you online?";
const NOT_THERE: &str = "GitHub has no update for Acorn there. Look on the releases page.";
const ODD_LIST: &str = "The list of updates is not as it should be, so Acorn ignored it.";
const NOT_SIGNED: &str = "This file was not signed by Acorn's maintainers as this version, so Acorn \
     threw it away. Nothing was changed.";

#[derive(Default)]
enum Stage {
    #[default]
    Nothing,
    /// A newer version has been announced. Nothing about it is proven.
    Offered(Box<Update>),
    /// Downloaded, and signed by the maintainers.
    Ready(Box<Update>, Vec<u8>),
}

pub(crate) struct Updates {
    source: Source,
    stage: Mutex<Stage>,
    /// Counts how often the user stopped a download.
    stops: watch::Sender<u64>,
    /// Held during a download and the installing, so there is one at a time.
    busy: AsyncMutex<()>,
}

impl Default for Updates {
    fn default() -> Self {
        Self::from(GITHUB)
    }
}

impl From<Source> for Updates {
    fn from(source: Source) -> Self {
        Self {
            source,
            stage: Mutex::default(),
            stops: watch::Sender::new(0),
            busy: AsyncMutex::default(),
        }
    }
}

impl Updates {
    fn set(&self, stage: Stage) {
        *self.stage.lock().unwrap_or_else(PoisonError::into_inner) = stage;
    }

    fn offered(&self) -> Option<Box<Update>> {
        match &*self.stage.lock().unwrap_or_else(PoisonError::into_inner) {
            Stage::Offered(update) => Some(update.clone()),
            _ => None,
        }
    }

    /// The version that is newer than this one, if there is any.
    async fn look(&self, updater: UpdaterBuilder) -> Result<Option<String>, String> {
        let _one = self.busy.try_lock().map_err(|_| BUSY.to_owned())?;
        self.set(Stage::Nothing);
        let list = Url::parse(self.source.list).map_err(|_| ODD_LIST.to_owned())?;
        let (most, time) = (self.source.most_list, self.source.time_list);
        let list = self.source.get(list, most, time, |_, _| {}).await?;
        let list = serde_json::from_slice(&list).map_err(|_| ODD_LIST.to_owned())?;
        // Not the plugin's own way of asking, which reads answers of any size. This one also
        // insists on a version in the signature, whatever the settings say.
        let update = match updater.build().and_then(|u| u.restore_update(list)) {
            Ok(Some(update)) => update,
            Ok(None) => return Ok(None),
            Err(Error::TargetNotFound(_) | Error::TargetsNotFound(_)) => {
                return Err("There is a new version, but no file for this computer.".to_owned());
            }
            Err(error) => {
                tracing::warn!(%error, "can't use the list of updates");
                return Err(ODD_LIST.to_owned());
            }
        };
        // Anything else is room for a message to the user, and no version we would offer.
        if !update
            .version
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.')
            || self.source.file_name(&update).is_none()
        {
            return Err(ODD_LIST.to_owned());
        }
        let version = update.version.clone();
        self.set(Stage::Offered(Box::new(update)));
        Ok(Some(version))
    }

    /// Whether the file is here and may be installed. `false`: the user stopped it.
    async fn download(&self, progress: impl FnMut(u64, Option<u64>)) -> Result<bool, String> {
        let mut stops = self.stops.subscribe();
        let _one = self.busy.try_lock().map_err(|_| BUSY.to_owned())?;
        let update = self
            .offered()
            .ok_or_else(|| "Look for an update first.".to_owned())?;
        let url = update.download_url.clone();
        let (most, time) = (self.source.most_file, self.source.time_file);
        let file = tokio::select! {
            file = self.source.get(url, most, time, progress) => file?,
            _ = stops.changed() => return Ok(false),
        };
        self.source.verify(&update, &file)?;
        self.set(Stage::Ready(update, file));
        Ok(true)
    }

    /// Put the new version in place of this one. On Windows, this ends Acorn if it works.
    async fn install(&self) -> Result<(), String> {
        let _one = self.busy.try_lock().map_err(|_| BUSY.to_owned())?;
        let stage = std::mem::take(&mut *self.stage.lock().unwrap_or_else(PoisonError::into_inner));
        let Stage::Ready(update, file) = stage else {
            self.set(stage);
            return Err("Download the update first.".to_owned());
        };
        let (done, update, file) = tauri::async_runtime::spawn_blocking(move || {
            // Checks the signature once more.
            (update.install(&file), update, file)
        })
        .await
        .map_err(|e| e.to_string())?;
        done.map_err(|error| {
            tracing::warn!(%error, "can't install the update");
            self.set(Stage::Ready(update, file));
            // On Windows, parts of Acorn have ended by then, such as watching edited files.
            let then = if cfg!(windows) {
                ". Close Acorn and open it again"
            } else {
                ""
            };
            format!("Acorn could not replace itself: {error}{then}")
        })
    }
}

const BUSY: &str = "Acorn is busy with an update already.";

impl Source {
    /// The file that `latest.json` names, if it is where our files are. Any other address would
    /// learn who updates Acorn, and when.
    fn file_name(&self, update: &Update) -> Option<String> {
        let folder = format!("{}v{}/", self.files, update.version);
        let name = update.download_url.as_str().strip_prefix(&folder)?;
        let plain = |b: u8| b.is_ascii_alphanumeric() || b"._-".contains(&b);
        (name.bytes().all(plain) && fits_here(name)).then(|| name.to_owned())
    }

    /// Whether the maintainers signed this very file, as this version, for this kind of computer.
    fn verify(&self, update: &Update, file: &[u8]) -> Result<(), String> {
        let refuse = |reason: &dyn std::fmt::Display| {
            tracing::warn!(%reason, "refused an update");
            Err(NOT_SIGNED.to_owned())
        };
        if let Err(error) = update.verify(file) {
            return refuse(&error);
        }
        // Each file of a version has a signature. Only the name in it, which is signed too, tells
        // one for another processor, which would leave an Acorn that doesn't start.
        if signed_name(&update.signature) != self.file_name(update) {
            return refuse(&"it is signed under another name");
        }
        Ok(())
    }

    /// Download at most `most` bytes, within `time`.
    async fn get(
        &self,
        url: Url,
        most: usize,
        time: Duration,
        mut progress: impl FnMut(u64, Option<u64>),
    ) -> Result<Vec<u8>, String> {
        const TOO_LARGE: &str = "The file is larger than an update can be, so Acorn stopped.";
        // No identifying details: a plain client name, no version, no cookies, no referrer.
        let client = reqwest::Client::builder()
            .https_only(self.https_only)
            .timeout(time)
            .read_timeout(self.silence)
            .redirect(redirect::Policy::custom(follow))
            .referer(false)
            .user_agent("acorn")
            .build()
            .map_err(|_| "could not set up a secure connection".to_owned())?;
        let mut answer = client
            .get(url)
            .send()
            .await
            .map_err(|_| UNREACHABLE.to_owned())?;
        if answer.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(NOT_THERE.to_owned());
        }
        if !answer.status().is_success() {
            return Err(format!("GitHub answered {}.", answer.status()));
        }
        let total = answer.content_length();
        if total.is_some_and(|t| t > most as u64) {
            return Err(TOO_LARGE.to_owned());
        }
        // In one piece: a growing one takes up to twice the room, and an old computer has little.
        let mut file = Vec::new();
        let expected = total.and_then(|t| usize::try_from(t).ok()).unwrap_or(0);
        file.try_reserve_exact(expected)
            .map_err(|_| "There is not enough free memory for the update.".to_owned())?;
        while let Some(chunk) = answer
            .chunk()
            .await
            .map_err(|_| "The download was interrupted.".to_owned())?
        {
            if file.len() + chunk.len() > most {
                return Err(TOO_LARGE.to_owned());
            }
            file.extend_from_slice(&chunk);
            progress(file.len() as u64, total);
        }
        file.shrink_to_fit();
        Ok(file)
    }
}

/// GitHub sends downloads on to another of its servers. Never to one without encryption.
fn follow(attempt: redirect::Attempt<'_>) -> redirect::Action {
    if attempt.url().scheme() != "https" {
        attempt.error("not encrypted")
    } else if attempt.previous().len() > 5 {
        attempt.error("sent on too often")
    } else {
        attempt.follow()
    }
}

/// Whether a file with this name is for this system and processor. The names are those in
/// `tools/sign-release.sh`.
fn fits_here(name: &str) -> bool {
    let end = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "_amd64.AppImage",
        ("linux", "aarch64") => "_aarch64.AppImage",
        ("windows", "x86_64") => "_x64-setup.exe",
        ("macos", _) => ".app.tar.gz",
        _ => return false,
    };
    name.ends_with(end)
}

/// The name of the file in a signature. Only worth something once the signature was checked.
fn signed_name(signature: &str) -> Option<String> {
    let text = String::from_utf8(STANDARD.decode(signature).ok()?).ok()?;
    let signature = minisign_verify::Signature::decode(&text).ok()?;
    let mut parts = signature.trusted_comment().split('\t');
    parts.find_map(|p| p.strip_prefix("file:").map(str::to_owned))
}

/// The plugin that checks and installs, for a build with a key. The page can't use its commands:
/// `capabilities/` doesn't name them.
pub(crate) fn plugin<R: Runtime>() -> Option<TauriPlugin<R, tauri_plugin_updater::Config>> {
    KEY.map(with_key)
}

fn with_key<R: Runtime>(key: &str) -> TauriPlugin<R, tauri_plugin_updater::Config> {
    tauri_plugin_updater::Builder::new()
        .pubkey(STANDARD.encode(key))
        .build()
}

/// How this Acorn gets its next version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum UpdateWay {
    /// It can replace itself.
    Itself,
    /// It can look, but was installed by a package manager, or in a way we don't know.
    ByHand,
    /// This build has no key to check an update with, so it doesn't even look.
    Never,
}

impl UpdateWay {
    fn of<R: Runtime>(app: &AppHandle<R>) -> Self {
        #[cfg(target_os = "linux")]
        let appimage = tauri::Manager::env(app).appimage.is_some();
        #[cfg(not(target_os = "linux"))]
        let appimage = false;
        let _ = app;
        let program = std::env::current_exe().unwrap_or_default();
        let bundle = tauri::utils::platform::bundle_type();
        Self::choose(KEY.is_some(), bundle.as_ref(), appimage, &program)
    }

    /// Only where we are sure. The plugin would overwrite any program it is part of.
    fn choose(key: bool, bundle: Option<&BundleType>, appimage: bool, program: &Path) -> Self {
        let itself = match bundle {
            Some(BundleType::AppImage) => appimage,
            Some(BundleType::Nsis) => true,
            // On macOS, the answer is `App` for a bare program as well.
            Some(BundleType::App) => program
                .ancestors()
                .nth(3)
                .is_some_and(|app| app.extension().is_some_and(|e| e == "app")),
            _ => false,
        };
        match (key, itself) {
            (false, _) => Self::Never,
            (true, true) => Self::Itself,
            (true, false) => Self::ByHand,
        }
    }
}

#[derive(Clone, Serialize)]
pub(crate) struct UpdateProgressDto {
    done: u64,
    /// As the server says. It may not say.
    total: Option<u64>,
}

/// What ends when Acorn starts again.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateClosesDto {
    sessions: usize,
    tunnels: usize,
    /// Acorn is open in another window or terminal. The update would pull the program from under it,
    /// and we can't ask there. `None` if that can't be found out.
    other_windows: Option<bool>,
}

#[tauri::command]
pub(crate) fn update_way(app: AppHandle) -> UpdateWay {
    UpdateWay::of(&app)
}

/// Ask GitHub for a newer version. The only time Acorn does that is when the user presses a button.
#[tauri::command]
pub(crate) async fn update_look(
    app: AppHandle,
    updates: State<'_, Updates>,
) -> Result<Option<String>, String> {
    if UpdateWay::of(&app) == UpdateWay::Never {
        return Err("This Acorn can't check updates, so it doesn't look for any.".to_owned());
    }
    let ending = app.clone();
    // Windows ends Acorn without the usual goodbye.
    let updater = app.updater_builder().on_before_exit(move || {
        crate::remote::delete_copies();
        ending.cleanup_before_exit();
    });
    updates.look(updater).await
}

#[tauri::command]
pub(crate) async fn update_download(
    app: AppHandle,
    updates: State<'_, Updates>,
    on_progress: Channel<UpdateProgressDto>,
) -> Result<bool, String> {
    must_replace_itself(&app)?;
    // The page needs no more than it can draw.
    const STEP: u64 = 512 * 1024;
    let mut told = 0;
    updates
        .download(|done, total| {
            if done - told >= STEP || total == Some(done) {
                told = done;
                let _ = on_progress.send(UpdateProgressDto { done, total });
            }
        })
        .await
}

#[tauri::command]
pub(crate) fn update_stop(updates: State<'_, Updates>) {
    updates.stops.send_modify(|n| *n += 1);
}

#[tauri::command]
pub(crate) async fn update_closes(
    state: State<'_, crate::AppState>,
    running: State<'_, crate::vaults::Running>,
) -> Result<UpdateClosesDto, String> {
    Ok(UpdateClosesDto {
        sessions: state.sessions.lock().await.len(),
        tunnels: state.active_tunnels.lock().await.len(),
        other_windows: running.others(),
    })
}

/// Install what was downloaded, and start again. The page has asked the user before.
#[tauri::command]
pub(crate) async fn update_install(
    app: AppHandle,
    updates: State<'_, Updates>,
    running: State<'_, crate::vaults::Running>,
) -> Result<(), String> {
    must_replace_itself(&app)?;
    if running.others() == Some(true) {
        return Err(
            "Acorn is open in another window or terminal too. Close that first.".to_owned(),
        );
    }
    updates.install().await?;
    app.request_restart();
    Ok(())
}

fn must_replace_itself(app: &AppHandle) -> Result<(), String> {
    if UpdateWay::of(app) == UpdateWay::Itself {
        Ok(())
    } else {
        Err("This Acorn can't replace itself.".to_owned())
    }
}

#[cfg(test)]
#[path = "update_attacks.rs"]
mod attacks;
