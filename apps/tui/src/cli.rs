//! Lightweight, zero-dependency CLI argument parser for `acorn-tui`.

use std::path::PathBuf;

use core_sync::Accept;

/// Where the synced vault lies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A folder on this computer that something else syncs.
    Folder(PathBuf),
    /// A folder on the user's own server, reached over SSH.
    Server { target: String, folder: String },
}

/// Parsed top-level command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Launch the interactive Ratatui host/snippet/tunnel/health browser.
    Tui,
    /// Connect directly to a host (by UUID, label, or `user@host:port`) with raw TTY passthrough.
    Connect {
        target: String,
        /// One of the saved addresses of the host, instead of its main one.
        address: Option<String>,
    },
    /// Export vault hosts and tunnels as OpenSSH `ssh_config(5)` (zero secrets).
    ExportConfig,
    /// Run the vault security & hygiene audit and print findings.
    Health,
    /// Run the optional built-in SSH agent over a `0600` Unix socket.
    Agent { socket: Option<PathBuf> },
    /// Run BYO-folder end-to-end encrypted vault sync.
    Sync {
        place: Place,
        accept: Accept,
        forget_missing: bool,
    },
    /// Open a vault from a sync folder on a computer that has none.
    Join { place: Place },
    /// List or remove trusted host keys from the vault.
    KnownHosts { remove: Option<String> },
    /// Import hosts from an OpenSSH config file (defaults to `~/.ssh/config`).
    ImportConfig { path: Option<PathBuf> },
    /// Replace the master password, for whoever knows it or has the recovery key.
    ChangePassword,
    /// Replace the recovery key. The old one stops working.
    NewRecoveryKey,
    /// Check an extension file and print every command it can run. Needs no vault.
    CheckExtension { file: PathBuf },
    /// Print CLI help text.
    Help,
}

/// Parsed CLI options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliArgs {
    pub vault_path: Option<PathBuf>,
    pub command: Command,
}

/// Parse CLI arguments (excluding `argv[0]`).
///
/// # Errors
/// Returns a human-readable error message on unknown flags or missing required values.
pub fn parse_args<I, S>(iter: I) -> Result<CliArgs, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let args: Vec<String> = iter.into_iter().map(|s| s.as_ref().to_owned()).collect();
    let mut vault_path: Option<PathBuf> = None;
    let mut i = 0usize;

    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" | "help" => {
                return Ok(CliArgs {
                    vault_path,
                    command: Command::Help,
                });
            }
            "--vault" => {
                i += 1;
                let Some(p) = args.get(i) else {
                    return Err("--vault requires a file path".into());
                };
                vault_path = Some(PathBuf::from(p));
                i += 1;
            }
            "connect" => {
                let (mut target, mut address) = (None, None);
                let mut rest = args[i + 1..].iter();
                while let Some(arg) = rest.next() {
                    match arg.as_str() {
                        "--address" if address.is_none() => {
                            let given = rest.next().filter(|a| !a.starts_with('-'));
                            address = Some(
                                given
                                    .ok_or("--address requires one of the addresses of the host")?
                                    .clone(),
                            );
                        }
                        other if other.starts_with('-') || target.is_some() => {
                            return Err(format!("unknown connect option: {other}"));
                        }
                        _ => target = Some(arg),
                    }
                }
                let Some(target) = target else {
                    return Err("connect requires a host ID, label, or user@host[:port]".into());
                };
                return Ok(CliArgs {
                    vault_path,
                    command: Command::Connect {
                        target: target.clone(),
                        address,
                    },
                });
            }
            "export-config" => {
                return Ok(CliArgs {
                    vault_path,
                    command: Command::ExportConfig,
                });
            }
            "health" => {
                return Ok(CliArgs {
                    vault_path,
                    command: Command::Health,
                });
            }
            name @ ("change-password" | "new-recovery-key") => {
                if i + 1 < args.len() {
                    // Above all, no password on the command line: every program can read it there.
                    return Err(format!(
                        "{name} takes no options; it asks for what it needs"
                    ));
                }
                return Ok(CliArgs {
                    vault_path,
                    command: if name == "change-password" {
                        Command::ChangePassword
                    } else {
                        Command::NewRecoveryKey
                    },
                });
            }
            "agent" => {
                i += 1;
                let mut socket = None;
                while i < args.len() {
                    if args[i] == "--socket" {
                        i += 1;
                        let Some(p) = args.get(i) else {
                            return Err("--socket requires a path".into());
                        };
                        socket = Some(PathBuf::from(p));
                        i += 1;
                    } else {
                        return Err(format!("unknown agent option: {}", args[i]));
                    }
                }
                return Ok(CliArgs {
                    vault_path,
                    command: Command::Agent { socket },
                });
            }
            name @ ("sync" | "join") => {
                let mut accept = Accept::default();
                let mut forget_missing = false;
                let mut folder = None;
                let mut server = None;
                let mut rest = args[i + 1..].iter();
                while let Some(arg) = rest.next() {
                    match arg.as_str() {
                        "--accept-older" if name == "sync" => accept.older = true,
                        "--accept-deletions" if name == "sync" => accept.deletions = true,
                        "--forget-missing" if name == "sync" => forget_missing = true,
                        "--server" if server.is_none() => {
                            let target = rest.next().filter(|t| !t.starts_with('-'));
                            server = Some(target.ok_or("--server requires a server")?.clone());
                        }
                        other if other.starts_with('-') || folder.is_some() => {
                            return Err(format!("unknown {name} option: {other}"));
                        }
                        path => folder = Some(path.to_owned()),
                    }
                }
                let place = match (server, folder) {
                    (Some(target), folder) => Place::Server {
                        target,
                        folder: folder.unwrap_or_default(),
                    },
                    (None, Some(folder)) => Place::Folder(folder.into()),
                    (None, None) => {
                        return Err(format!("{name} requires a folder path, or --server"));
                    }
                };
                return Ok(CliArgs {
                    vault_path,
                    command: if name == "sync" {
                        Command::Sync {
                            place,
                            accept,
                            forget_missing,
                        }
                    } else {
                        Command::Join { place }
                    },
                });
            }
            "check-extension" => {
                let [file] = &args[i + 1..] else {
                    return Err("check-extension requires one file".into());
                };
                return Ok(CliArgs {
                    vault_path,
                    command: Command::CheckExtension { file: file.into() },
                });
            }
            "known-hosts" => {
                i += 1;
                let remove = match args.get(i).map(String::as_str) {
                    None | Some("ls" | "list") => None,
                    Some("rm" | "remove") => {
                        i += 1;
                        let Some(target) = args.get(i) else {
                            return Err("known-hosts rm requires a host or host:port".into());
                        };
                        Some(target.clone())
                    }
                    Some(other) => {
                        return Err(format!("unknown known-hosts subcommand: {other}"));
                    }
                };
                return Ok(CliArgs {
                    vault_path,
                    command: Command::KnownHosts { remove },
                });
            }
            "import-config" => {
                i += 1;
                let path = args.get(i).map(PathBuf::from);
                return Ok(CliArgs {
                    vault_path,
                    command: Command::ImportConfig { path },
                });
            }
            other => {
                return Err(format!("unknown command or flag: {other}"));
            }
        }
    }

    Ok(CliArgs {
        vault_path,
        command: Command::Tui,
    })
}

/// Usage string printed by `--help`.
pub const HELP_TEXT: &str = "\
acorn-tui — Local-first SSH client & vault TUI/CLI

USAGE:
  acorn-tui [--vault <path>]                     Launch interactive Ratatui browser
  acorn-tui [--vault <path>] connect <target>    Connect via raw TTY passthrough
                                                 (--address A: another saved address of the host)
  acorn-tui [--vault <path>] export-config       Export OpenSSH ssh_config(5) (no secrets)
  acorn-tui [--vault <path>] health              Run vault security & hygiene audit
  acorn-tui [--vault <path>] agent [--socket P]  Run built-in vault SSH agent (0600 socket)
  acorn-tui [--vault <path>] sync <folder>       Sync the vault through a folder, encrypted
                                                 (--accept-older: use a folder that went back,
                                                 --accept-deletions: also when much would go,
                                                 --forget-missing: computers you don't use any more)
  acorn-tui [--vault <path>] sync --server <host> [folder]
                                                 The same through your own SSH server
  acorn-tui [--vault <path>] join --server <user@host[:port]> [folder]
                                                 Open a vault from your own SSH server
  acorn-tui [--vault <path>] join <folder>       Open a synced vault on a new computer
  acorn-tui [--vault <path>] known-hosts [rm H]  List or remove trusted host keys
  acorn-tui [--vault <path>] import-config [P]   Import hosts from ssh_config(5)
  acorn-tui [--vault <path>] change-password     Choose a new master password
                                                 (needs the present one or the recovery key)
  acorn-tui [--vault <path>] new-recovery-key    Get a new recovery key; the old one stops working
  acorn-tui check-extension <file>               Check an extension and list its commands
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_never_taken_from_the_command_line() {
        for (name, command) in [
            ("change-password", Command::ChangePassword),
            ("new-recovery-key", Command::NewRecoveryKey),
        ] {
            assert_eq!(parse_args([name]).unwrap().command, command);
            let refused = parse_args([name, "hunter2-hunter2"]).unwrap_err();
            assert!(!refused.contains("hunter2"), "{refused}");
        }
    }

    #[test]
    fn check_extension_takes_one_file() {
        let parsed = parse_args(["check-extension", "a.json"]).unwrap();
        assert_eq!(
            parsed.command,
            Command::CheckExtension {
                file: "a.json".into()
            }
        );
        assert!(parse_args(["check-extension"]).is_err());
        assert!(parse_args(["check-extension", "a", "b"]).is_err());
    }

    #[test]
    fn parses_all_subcommands_and_global_vault_flag() {
        assert_eq!(
            parse_args::<_, &str>([]).unwrap(),
            CliArgs {
                vault_path: None,
                command: Command::Tui,
            }
        );
        assert_eq!(
            parse_args(["--vault", "/tmp/v.db", "connect", "prod-api"]).unwrap(),
            CliArgs {
                vault_path: Some(PathBuf::from("/tmp/v.db")),
                command: Command::Connect {
                    target: "prod-api".into(),
                    address: None,
                },
            }
        );
        // Before or after the host, and never ignored.
        for args in [
            ["connect", "nas", "--address", "100.64.0.7"],
            ["connect", "--address", "100.64.0.7", "nas"],
        ] {
            assert_eq!(
                parse_args(args).unwrap().command,
                Command::Connect {
                    target: "nas".into(),
                    address: Some("100.64.0.7".into()),
                }
            );
        }
        for wrong in [
            &["connect", "nas", "--address"][..],
            &["connect", "nas", "extra"],
            &["connect", "nas", "--port", "22"],
        ] {
            assert!(parse_args(wrong).is_err(), "{wrong:?}");
        }
        assert_eq!(
            parse_args(["export-config"]).unwrap().command,
            Command::ExportConfig
        );
        assert_eq!(parse_args(["health"]).unwrap().command, Command::Health);
        assert_eq!(
            parse_args(["agent", "--socket", "/tmp/a.sock"])
                .unwrap()
                .command,
            Command::Agent {
                socket: Some(PathBuf::from("/tmp/a.sock")),
            }
        );
        assert_eq!(
            parse_args(["sync", "/tmp/sync-dir"]).unwrap().command,
            Command::Sync {
                place: Place::Folder(PathBuf::from("/tmp/sync-dir")),
                accept: Accept::default(),
                forget_missing: false,
            }
        );
        assert_eq!(
            parse_args(["sync", "/s", "--accept-older"])
                .unwrap()
                .command,
            Command::Sync {
                place: Place::Folder(PathBuf::from("/s")),
                accept: Accept {
                    older: true,
                    deletions: false
                },
                forget_missing: false,
            }
        );
        assert_eq!(
            parse_args(["join", "/s"]).unwrap().command,
            Command::Join {
                place: Place::Folder(PathBuf::from("/s")),
            }
        );
        assert!(parse_args(["join"]).is_err());
        let server = |folder: &str| Place::Server {
            target: "me@nas".into(),
            folder: folder.into(),
        };
        assert_eq!(
            parse_args(["join", "--server", "me@nas"]).unwrap().command,
            Command::Join { place: server("") }
        );
        assert_eq!(
            parse_args([
                "sync",
                "--server",
                "me@nas",
                "backup/acorn",
                "--accept-older"
            ])
            .unwrap()
            .command,
            Command::Sync {
                place: server("backup/acorn"),
                accept: Accept {
                    older: true,
                    deletions: false
                },
                forget_missing: false,
            }
        );
        assert!(parse_args(["sync", "--server"]).is_err());
        assert!(parse_args(["sync", "--server", "--accept-older"]).is_err());
        assert!(parse_args(["join", "/s", "--forget-missing"]).is_err());
        assert!(parse_args(["sync", "/s", "/t"]).is_err());
        assert_eq!(
            parse_args(["known-hosts"]).unwrap().command,
            Command::KnownHosts { remove: None }
        );
        assert_eq!(
            parse_args(["known-hosts", "rm", "prod.example.com:2222"])
                .unwrap()
                .command,
            Command::KnownHosts {
                remove: Some("prod.example.com:2222".into()),
            }
        );
        assert_eq!(
            parse_args(["import-config", "/tmp/ssh_config"])
                .unwrap()
                .command,
            Command::ImportConfig {
                path: Some(PathBuf::from("/tmp/ssh_config")),
            }
        );
        assert!(parse_args(["known-hosts", "rm"]).is_err());
        assert!(parse_args(["connect"]).is_err());
        assert!(parse_args(["--unknown"]).is_err());
    }
}
