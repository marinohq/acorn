//! Several vaults, each with a password, a window and page storage of its own. Another vault is
//! another Acorn: nothing of an open one can show up beside a locked one.

use std::ffi::OsString;
use std::path::PathBuf;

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
        let mut args = args.skip_while(|a| a != "--vault");
        if args.next().is_none() {
            return Ok(Self::default());
        }
        let name = args.next().unwrap_or_default();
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

    /// The same for macOS, which wants a number (and has it since macOS 14).
    #[cfg(target_os = "macos")]
    pub(crate) fn page_number(&self) -> Option<[u8; 16]> {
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
}

/// The vaults on this computer. Their names are the names of folders, and no secret.
#[tauri::command(async)]
pub(crate) fn vaults_list(chosen: State<'_, Chosen>) -> VaultChoiceDto {
    VaultChoiceDto {
        current: chosen.name(),
        names: core_platform::vaults_dir()
            .map(|d| core_platform::named_vaults(&d))
            .unwrap_or_default(),
    }
}

/// Open another vault in a window of its own. One that doesn't exist is made there.
#[tauri::command(async)]
pub(crate) fn vault_window(name: Option<String>) -> Result<(), String> {
    let name = name.map(|n| core_platform::vault_name(&n)).transpose()?;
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
    fn each_vault_has_its_own_folder() {
        let usual = chosen(&["acorn"]).unwrap();
        assert!(usual.database().is_none() && usual.page_storage().is_none());
        assert!(usual.title().is_none());

        let work = chosen(&["acorn", "--vault", "work"]).unwrap();
        let folder = work.folder.clone().unwrap();
        assert!(work.database().unwrap().starts_with(&folder));
        assert!(work.page_storage().unwrap().starts_with(&folder));
        assert_eq!(work.title().unwrap(), "Acorn: work");

        // Never the usual vault by mistake.
        assert!(chosen(&["acorn", "--vault"]).is_err());
        assert!(chosen(&["acorn", "--vault", "../x"]).is_err());
    }
}
