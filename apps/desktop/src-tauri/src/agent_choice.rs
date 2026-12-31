//! Which SSH agent signs for hosts without a credential: the system's, or that of a password
//! manager. An app started from the desktop often doesn't get the `SSH_AUTH_SOCK` of the shell.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

use core_ssh::SshConfig;
use serde::Serialize;

static CHOSEN: RwLock<Option<PathBuf>> = RwLock::new(None);

/// The settings every connection of this app starts from.
pub(crate) fn ssh_config() -> SshConfig {
    SshConfig {
        agent_socket: CHOSEN.read().ok().and_then(|c| c.clone()),
        ..SshConfig::default()
    }
}

/// Use this agent from the next connection on. Nothing means the system's.
#[tauri::command]
pub(crate) fn agent_use(path: Option<String>) -> Result<(), String> {
    let path = path
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty())
        .map(|p| full_path(&p, crate::user_home().as_deref()))
        .transpose()?;
    *CHOSEN
        .write()
        .map_err(|_| "state lock poisoned".to_owned())? = path;
    Ok(())
}

fn full_path(typed: &str, home: Option<&Path>) -> Result<PathBuf, String> {
    let path = match (typed.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(typed),
    };
    if path.is_absolute() {
        Ok(path)
    } else {
        Err("Enter the full path of the agent's socket, or one that starts with ~/.".to_owned())
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct FoundAgent {
    name: &'static str,
    path: String,
}

/// Agents of password managers that are on this computer. Only looks whether the sockets exist.
#[tauri::command(async)]
pub(crate) fn agents_found() -> Vec<FoundAgent> {
    crate::user_home().map_or_else(Vec::new, |home| found_in(&home))
}

/// The places these programs document. On Windows they take the place of the system's agent.
fn found_in(home: &Path) -> Vec<FoundAgent> {
    const PLACES: [(&str, &str); 6] = [
        ("Bitwarden", ".bitwarden-ssh-agent.sock"),
        (
            "Bitwarden (Flatpak)",
            ".var/app/com.bitwarden.desktop/data/.bitwarden-ssh-agent.sock",
        ),
        (
            "Bitwarden (Snap)",
            "snap/bitwarden/current/.bitwarden-ssh-agent.sock",
        ),
        (
            "Bitwarden (App Store)",
            "Library/Containers/com.bitwarden.desktop/Data/.bitwarden-ssh-agent.sock",
        ),
        ("1Password", ".1password/agent.sock"),
        (
            "1Password",
            "Library/Group Containers/2BUA8C4S2C.com.1password/t/agent.sock",
        ),
    ];
    PLACES
        .iter()
        .map(|(name, place)| (*name, home.join(place)))
        .filter(|(_, path)| path.exists())
        .map(|(name, path)| FoundAgent {
            name,
            path: path.display().to_string(),
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_path_may_start_at_home_but_not_anywhere() {
        let home = std::env::temp_dir();
        assert_eq!(
            full_path("~/a.sock", Some(&home)).unwrap(),
            home.join("a.sock")
        );
        let whole = home.join("b.sock");
        assert_eq!(full_path(whole.to_str().unwrap(), None).unwrap(), whole);
        assert!(full_path("agent.sock", Some(&home)).is_err());
        assert!(full_path("~/a.sock", None).is_err());
    }

    #[test]
    fn offers_only_agents_that_are_there() {
        let home = std::env::temp_dir().join(format!("acorn-agents-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(home.join(".1password")).unwrap();
        assert!(found_in(&home).is_empty());
        std::fs::write(home.join(".1password/agent.sock"), "").unwrap();
        let found = found_in(&home);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "1Password");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn every_connection_uses_the_chosen_agent() {
        let socket = std::env::temp_dir().join("acorn-no-such-agent.sock");
        agent_use(Some(socket.display().to_string())).unwrap();
        assert_eq!(ssh_config().agent_socket, Some(socket));
        agent_use(Some("  ".to_owned())).unwrap();
        assert_eq!(ssh_config().agent_socket, None);
    }
}
