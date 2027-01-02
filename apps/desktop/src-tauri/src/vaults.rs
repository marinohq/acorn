//! Several vaults, each with a password, a window and page storage of its own. Another vault is
//! another Acorn: nothing of an open one can show up beside a locked one.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::State;

/// Which vault this Acorn is for.
#[derive(Default)]
pub(crate) struct Chosen {
    /// Folder of a vault with a name. `None`: the usual one.
    folder: Option<PathBuf>,
}

impl Chosen {
    /// From the command line: `--vault <name>`.
    pub(crate) fn from_args(args: impl Iterator<Item = OsString>) -> Result<Self, String> {
        const OPTION: &str = "--vault";
        let joined = |a: &OsString| {
            let value = a.to_string_lossy();
            Some(OsString::from(
                value.strip_prefix(OPTION)?.strip_prefix('=')?,
            ))
        };
        let mut args = args.skip_while(|a| a != OPTION && joined(a).is_none());
        let Some(option) = args.next() else {
            return Ok(Self::default());
        };
        let name = joined(&option).or_else(|| args.next()).unwrap_or_default();
        let name = name
            .to_str()
            .ok_or("The name of the vault can't be read.")?;
        let vaults = core_platform::vaults_dir().ok_or("No home folder was found.")?;
        Ok(Self {
            folder: Some(core_platform::vault_folder(&vaults, name)?),
        })
    }

    fn name(&self) -> Option<String> {
        Some(self.folder.as_ref()?.file_name()?.to_string_lossy().into())
    }

    pub(crate) fn usual(&self) -> bool {
        self.folder.is_none()
    }

    pub(crate) fn database(&self) -> Option<PathBuf> {
        self.folder.as_deref().map(core_platform::vault_in)
    }

    pub(crate) fn title(&self) -> Option<String> {
        self.name().map(|n| format!("Acorn: {n}"))
    }

    /// Where the page keeps its settings, workspaces and recent hosts.
    pub(crate) fn page_storage(&self) -> Option<PathBuf> {
        self.folder.as_ref().map(|f| f.join("page"))
    }

    /// A name for the socket of the SSH agent. Short, since a path to a socket can't be long.
    #[cfg(unix)]
    pub(crate) fn agent_socket(&self) -> String {
        self.number().map_or_else(
            || "ssh-agent.sock".to_owned(),
            |n| {
                format!(
                    "ssh-agent-{:02x}{:02x}{:02x}{:02x}.sock",
                    n[0], n[1], n[2], n[3]
                )
            },
        )
    }

    /// Stands for the vault where a name doesn't fit, such as the page storage of macOS.
    #[cfg(unix)]
    pub(crate) fn number(&self) -> Option<[u8; 16]> {
        use std::hash::{Hash as _, Hasher as _};

        let name = self.name()?.to_lowercase();
        let half = |salt: u8| {
            // Always the same for a name. Not for security: it only keeps two folders apart.
            #[allow(deprecated)]
            let mut hash = std::hash::SipHasher::new();
            (salt, &name).hash(&mut hash);
            hash.finish().to_be_bytes()
        };
        let mut number = [0; 16];
        number[..8].copy_from_slice(&half(1));
        number[8..].copy_from_slice(&half(2));
        Some(number)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VaultChoiceDto {
    /// `null` is the usual vault.
    current: Option<String>,
    names: Vec<String>,
    /// The ones that an Acorn has open now.
    open: Vec<Option<String>>,
}

/// The database of a vault with this name, or of the usual one.
fn database_of(name: Option<&str>) -> Option<PathBuf> {
    let Some(name) = name else {
        return core_platform::vault_path();
    };
    let folder = core_platform::vault_folder(&core_platform::vaults_dir()?, name).ok()?;
    Some(core_platform::vault_in(&folder))
}

fn is_open(name: Option<&str>) -> bool {
    database_of(name).is_some_and(|d| core_platform::is_open(&d))
}

/// Says that this Acorn has its vault open. Kept until it ends.
pub(crate) struct OpenMark(pub(crate) Option<std::fs::File>);

impl Chosen {
    /// Whether another Acorn is open, with this vault or another one.
    pub(crate) fn others_open(&self, mark: &OpenMark) -> bool {
        if mark
            .0
            .as_ref()
            .is_some_and(core_platform::is_open_elsewhere)
        {
            return true;
        }
        let own = self.name();
        let names = core_platform::vaults_dir()
            .map(|d| core_platform::named_vaults(&d))
            .unwrap_or_default();
        std::iter::once(None)
            .chain(names.into_iter().map(Some))
            .any(|n| n != own && is_open(n.as_deref()))
    }
}

/// The vaults on this computer. Their names are the names of folders, and no secret.
#[tauri::command(async)]
pub(crate) fn vaults_list(chosen: State<'_, Chosen>) -> VaultChoiceDto {
    let names = core_platform::vaults_dir()
        .map(|d| core_platform::named_vaults(&d))
        .unwrap_or_default();
    let all = std::iter::once(None).chain(names.iter().cloned().map(Some));
    VaultChoiceDto {
        current: chosen.name(),
        open: all.filter(|n| is_open(n.as_deref())).collect(),
        names,
    }
}

/// A page that was taken over could start Acorn until the computer stops.
const BETWEEN_STARTS: Duration = Duration::from_secs(2);
static LAST_START: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether another Acorn may start at `now`. If so, that counts as the last start.
fn may_start(last: &mut Option<Instant>, now: Instant) -> bool {
    let may = last.is_none_or(|l| now.duration_since(l) >= BETWEEN_STARTS);
    if may {
        *last = Some(now);
    }
    may
}

/// Open another vault in a window of its own. One that doesn't exist is made there.
#[tauri::command(async)]
pub(crate) fn vault_window(name: Option<String>) -> Result<(), String> {
    let name = name.map(|n| core_platform::vault_name(&n)).transpose()?;
    // Two windows with one vault would overwrite each other's settings.
    if is_open(name.as_deref()) {
        return Err("This vault is open already, in another window.".to_owned());
    }
    let mut last = LAST_START
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    if !may_start(&mut last, Instant::now()) {
        return Err("Another window is opening. Try again in a moment.".to_owned());
    }
    drop(last);
    core_platform::start_with_vault(name.as_deref()).map_err(|e| e.to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn chosen(args: &[&str]) -> Result<Chosen, String> {
        Chosen::from_args(args.iter().map(OsString::from))
    }

    #[test]
    fn windows_open_one_after_the_other() {
        let (mut last, start) = (None, Instant::now());
        assert!(may_start(&mut last, start));
        assert!(!may_start(&mut last, start + BETWEEN_STARTS / 2));
        assert!(may_start(&mut last, start + BETWEEN_STARTS));
    }

    #[test]
    fn each_vault_has_its_own_folder() {
        let usual = chosen(&["acorn"]).unwrap();
        assert!(usual.database().is_none() && usual.page_storage().is_none());
        assert!(usual.title().is_none());

        let work = chosen(&["acorn", "--vault", "work"]).unwrap();
        let folder = work.folder.clone().unwrap();
        assert!(work.database().unwrap().starts_with(&folder));
        assert!(work.page_storage().unwrap().starts_with(&folder));
        assert_eq!(work.title().unwrap(), "Acorn: work");

        let joined = chosen(&["acorn", "--vault=work"]).unwrap();
        assert_eq!(joined.folder, work.folder);
        #[cfg(unix)]
        {
            assert_eq!(usual.agent_socket(), "ssh-agent.sock");
            assert_ne!(work.agent_socket(), usual.agent_socket());
            assert_ne!(
                work.agent_socket(),
                chosen(&["acorn", "--vault", "lab"]).unwrap().agent_socket()
            );
            // Written into people's shell settings, so it has to stay.
            assert_eq!(work.agent_socket(), "ssh-agent-73e70ae7.sock");
        }

        // Never the usual vault by mistake.
        assert!(chosen(&["acorn", "--vault="]).is_err());
        assert!(chosen(&["acorn", "--vault"]).is_err());
        assert!(chosen(&["acorn", "--vault", "../x"]).is_err());
    }
}
