//! `acorn-tui` — Fast, local-first Ratatui TUI & CLI SSH client sharing the Acorn Rust core.

mod app;
mod cli;
mod connect;
mod keys;
mod overlay;
mod prefs;
mod ui;

use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[cfg(unix)]
use core_domain::CredentialSecret;
use core_domain::{
    HealthSeverity, ItemKind, ItemMeta, ItemPayload, Label, Timestamp, VaultId, VaultInfo,
};
use core_sftp::SftpClient;
use core_ssh::Session;
#[cfg(unix)]
use core_ssh::{AgentKeyRing, SshAgentServer};
use core_sshconfig::{
    ParseOptions, StdConfigFs, default_config_path, export_ssh_config, load as load_ssh_config,
    plan_import,
};
use core_store::{VaultIndex, VaultStore};
use core_sync::{
    Accept, SyncComputer, SyncError, SyncReport, join_contents, join_vault, merge_folder,
    sync_vault, vaults_in_folder,
};
use core_sync_ssh::RemoteFolder;
use core_term::{LaunchSpec, Terminal as ExternalTerminal, detect_terminals, launch};
use core_vault::{
    KdfParams, MIN_PASSWORD_CHARS, RecoveryKey, UnlockedVault, VaultHeader, check_new_password,
    create_vault, renew_recovery_key, replace_password, unlock_with_password,
};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::{Backend, CrosstermBackend};
use secrecy::{ExposeSecret, SecretString};

use crate::app::{ActiveTab, TuiAction, TuiApp};
use crate::cli::{Command, HELP_TEXT, Place, parse_args};
use crate::keys::{Action, Key};
use crate::overlay::Overlay;
use crate::prefs::Prefs;

#[tokio::main]
async fn main() {
    let _ = core_platform::no_memory_in_core_dumps();
    core_platform::keep_crash_notes("tui", env!("CARGO_PKG_VERSION"), leave_terminal_usable);
    let _ = core_platform::protect_data_dir();
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("error: {msg}\n\n{HELP_TEXT}");
            std::process::exit(2);
        }
    };

    if args.command == Command::Help {
        print!("{HELP_TEXT}");
        return;
    }

    if let Command::CheckExtension { file } = &args.command {
        match check_extension(file) {
            Ok(report) => print!("{report}"),
            Err(e) => {
                eprintln!("{}: {e}", file.display());
                std::process::exit(1);
            }
        }
        return;
    }

    let result = match args.vault_path.map_or_else(find_vault, Ok) {
        Ok(path) => run_command(&path, args.command).await,
        Err(e) => Err(e),
    };
    if let Err(e) = result {
        eprintln!("acorn-tui: {}", printable_lines(&e));
        std::process::exit(1);
    }
}

/// After a crash the shell would otherwise have no echo and no cursor.
fn leave_terminal_usable() {
    // A task that crashes on another thread doesn't end the program, which still draws.
    if std::thread::current().name() != Some("main")
        || !crossterm::terminal::is_raw_mode_enabled().unwrap_or(false)
    {
        return;
    }
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen, crossterm::cursor::Show);
    if let Some(path) = core_platform::note_path("tui") {
        eprintln!(
            "There is a note about this crash, only on this computer: {}",
            path.display()
        );
    }
}

/// What an extension's author, or someone deciding whether to add it, needs to see.
fn check_extension(file: &Path) -> Result<String, String> {
    use std::fmt::Write as _;

    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let ext = core_domain::Extension::parse(&text).map_err(|e| e.to_string())?;
    let mut out = format!("{} by {}: valid. It can run:\n", ext.name, ext.author);
    let mut list = |title: &str, command: &str| {
        let _ = writeln!(out, "  {title}\n    {command}");
    };
    for v in &ext.views {
        list(&format!("List {}", v.title), &v.command);
        for a in &v.actions {
            list(&a.title, &a.command);
        }
    }
    for a in &ext.actions {
        list(&a.title, &a.command);
    }
    Ok(out)
}

/// The vault shared with the desktop app.
///
/// `acorn-tui` used to keep its own. If only that one exists, offer to share it.
fn find_vault() -> Result<PathBuf, String> {
    let shared = core_platform::vault_path()
        .ok_or("no home folder found. Name the vault with --vault <path>")?;
    let Some(old) = core_platform::old_tui_vault() else {
        return Ok(shared);
    };
    if shared.exists() && has_vault(&shared)? {
        eprintln!(
            "Note: there is a second vault from an older version at {}. Open it with --vault.",
            old.display()
        );
        return Ok(shared);
    }
    eprintln!(
        "Your vault is at {}, where the desktop app doesn't look.",
        old.display()
    );
    eprint!("Move it to {} so both use it? [yes/no]: ", shared.display());
    let _ = io::stderr().flush();
    let mut answer = String::new();
    io::stdin()
        .read_line(&mut answer)
        .map_err(|e| format!("failed to read the answer: {e}"))?;
    if !answer.trim().eq_ignore_ascii_case("yes") {
        eprintln!("Not moved. Using it where it is.");
        return Ok(old);
    }
    // Opening and closing it writes anything SQLite still kept beside the file.
    drop(VaultStore::open(&old).map_err(|e| format!("failed to open vault DB: {e}"))?);
    if shared.exists() {
        // The desktop app was opened once and made an empty database.
        std::fs::remove_file(&shared).map_err(|e| format!("could not move the vault: {e}"))?;
    }
    core_platform::move_vault(&old, &shared).map_err(|e| format!("could not move it: {e}"))?;
    Ok(shared)
}

fn has_vault(path: &Path) -> Result<bool, String> {
    let store = VaultStore::open(path).map_err(|e| format!("failed to open vault DB: {e}"))?;
    let vaults = store.list_vaults().map_err(|e| e.to_string())?;
    Ok(!vaults.is_empty())
}

async fn run_command(vault_path: &Path, cmd: Command) -> Result<(), String> {
    if let Some(parent) = vault_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create vault directory: {e}"))?;
    }
    let store =
        VaultStore::open(vault_path).map_err(|e| format!("failed to open vault DB: {e}"))?;
    if let Command::Join { place } = &cmd {
        return match place {
            Place::Folder(folder) => run_join(&store, folder),
            Place::Server { target, folder } => run_join_server(&store, target, folder).await,
        };
    }
    if cmd == Command::ChangePassword {
        return run_change_password(&store);
    }
    if cmd == Command::NewRecoveryKey {
        return run_new_recovery_key(&store);
    }
    let (unlocked, mut index) = unlock_or_init(&store)?;

    match cmd {
        Command::Help
        | Command::Join { .. }
        | Command::ChangePassword
        | Command::NewRecoveryKey
        | Command::CheckExtension { .. } => Ok(()),
        Command::ExportConfig => {
            let hosts = index.complete_hosts();
            let tunnels: Vec<_> = index.tunnels().cloned().collect();
            print!("{}", export_ssh_config(&hosts, &tunnels));
            Ok(())
        }
        Command::Health => {
            let report = index.health_report();
            if report.findings.is_empty() {
                println!("OK: 0 security or hygiene findings.");
            } else {
                for f in &report.findings {
                    let sev = match f.severity {
                        HealthSeverity::Critical => "CRITICAL",
                        HealthSeverity::Warning => "WARNING",
                        HealthSeverity::Info => "INFO",
                    };
                    println!("[{sev}] {}", f.message);
                }
            }
            Ok(())
        }
        Command::Connect { target, address } => {
            let code =
                connect::run_connect(&store, &unlocked, &mut index, &target, address.as_deref())
                    .await?;
            if code != 0 {
                std::process::exit(code);
            }
            Ok(())
        }
        Command::Agent { socket } => run_agent(&index, socket).await,
        Command::Sync {
            place,
            accept,
            forget_missing,
        } => {
            let mut report = match place {
                Place::Folder(folder) => {
                    sync_vault(&store, &unlocked, &folder, accept).map_err(|e| sync_failed(&e))?
                }
                Place::Server { target, folder } => {
                    let session =
                        connect::sign_in(&store, &unlocked, &mut index, &target, None).await?;
                    let done = sync_server(&store, &unlocked, &session, &folder, accept).await;
                    let _ = session.disconnect().await;
                    done?
                }
            };
            if forget_missing {
                store
                    .forget_sync_devices(unlocked.vault_id(), &report.missing)
                    .map_err(|e| e.to_string())?;
                report.computers.retain(|c| !c.missing);
            }
            say_synced(&report);
            Ok(())
        }
        Command::KnownHosts { remove } => run_known_hosts(&store, &unlocked, &mut index, remove),
        Command::ImportConfig { path } => run_import_config(&store, &unlocked, &mut index, path),
        Command::Tui => run_tui(vault_path, &store, &unlocked, &mut index).await,
    }
}

fn unlock_or_init(store: &VaultStore) -> Result<(UnlockedVault, VaultIndex), String> {
    let vaults = store
        .list_vaults()
        .map_err(|e| format!("failed to list vaults: {e}"))?;

    if let Some(info) = vaults.first() {
        let (_, header) = store
            .get_vault(info.id)
            .map_err(|e| format!("failed to read vault header: {e}"))?;
        let pw = prompt_secret(&format!(
            "Unlock vault '{}' — Master password: ",
            info.name.as_str()
        ))?;
        let unlocked =
            unlock_with_password(&header, &pw).map_err(|e| format!("unlock failed: {e}"))?;
        let items = store
            .list_items(&unlocked)
            .map_err(|e| format!("failed to decrypt vault items: {e}"))?;
        return Ok((unlocked, VaultIndex::from_items(items)));
    }

    eprintln!("No local vault found. Creating a new local vault...");
    let pw = prompt_new_password()?;
    let (unlocked, recovery) = new_vault(store, &pw)?;
    show_recovery_key(&recovery)?;
    Ok((unlocked, VaultIndex::default()))
}

/// Create the vault of this computer, as strong as the desktop app makes it.
fn new_vault(
    store: &VaultStore,
    password: &SecretString,
) -> Result<(UnlockedVault, RecoveryKey), String> {
    let id = VaultId::new();
    let (header, unlocked, recovery) = create_vault(id, password, KdfParams::default())
        .map_err(|e| format!("failed to create vault: {e}"))?;
    let info = VaultInfo {
        id,
        name: Label::new("Personal").map_err(|e| e.to_string())?,
        created_at: Timestamp::now(),
    };
    store
        .create_vault(&info, &header)
        .map_err(|e| format!("failed to persist vault: {e}"))?;
    Ok((unlocked, recovery))
}

fn prompt_new_password() -> Result<SecretString, String> {
    let password = prompt_secret(&format!(
        "Choose master password (min {MIN_PASSWORD_CHARS} chars): "
    ))?;
    check_new_password(&password).map_err(|e| e.to_string())?;
    let confirm = prompt_secret("Confirm master password: ")?;
    if password.expose_secret() != confirm.expose_secret() {
        return Err("master passwords did not match".into());
    }
    Ok(password)
}

/// Show the key once, and wait until the user says it is saved.
fn show_recovery_key(recovery: &RecoveryKey) -> Result<(), String> {
    let crockford = recovery.to_crockford();
    let code = crockford.expose_secret();
    let tail = code.get(code.len().saturating_sub(4)..).unwrap_or("");
    eprintln!("\nIMPORTANT — Save your one-time recovery key in a safe place:\n  {code}\n");
    loop {
        eprint!("Type the last 4 characters ({tail}) or 'saved' to confirm: ");
        let _ = io::stderr().flush();
        let mut ack = String::new();
        let n = io::stdin()
            .read_line(&mut ack)
            .map_err(|e| format!("failed to read confirmation: {e}"))?;
        let trimmed = ack.trim();
        if n == 0 || trimmed.eq_ignore_ascii_case("saved") || trimmed.eq_ignore_ascii_case(tail) {
            return Ok(());
        }
        eprintln!("Please save your recovery key and type '{tail}' or 'saved'.");
    }
}

/// The header of this computer's vault.
fn stored_header(store: &VaultStore) -> Result<VaultHeader, String> {
    let vaults = store.list_vaults().map_err(|e| e.to_string())?;
    let info = vaults.first().ok_or("there is no vault yet")?;
    let (_, header) = store.get_vault(info.id).map_err(|e| e.to_string())?;
    Ok(header)
}

/// `current` is the present master password or the recovery key.
fn change_password(
    store: &VaultStore,
    current: &SecretString,
    new: &SecretString,
) -> Result<(), String> {
    let header = replace_password(&stored_header(store)?, current, new)
        .map_err(|e| format!("not changed: {e}"))?;
    store
        .update_header(&header)
        .map_err(|e| format!("not changed: {e}"))
}

/// The new key counts from now on, and the old one no longer.
fn new_recovery_key(store: &VaultStore, password: &SecretString) -> Result<RecoveryKey, String> {
    let (header, recovery) = renew_recovery_key(&stored_header(store)?, password)
        .map_err(|e| format!("not changed: {e}"))?;
    store
        .update_header(&header)
        .map_err(|e| format!("not changed: {e}"))?;
    Ok(recovery)
}

const OTHER_COMPUTERS: &str = "Other computers learn of it when they sync.";

fn run_change_password(store: &VaultStore) -> Result<(), String> {
    stored_header(store)?;
    let current = prompt_secret("Present master password, or the recovery key: ")?;
    let new = prompt_new_password()?;
    change_password(store, &current, &new)?;
    println!("The master password is changed. {OTHER_COMPUTERS}");
    Ok(())
}

fn run_new_recovery_key(store: &VaultStore) -> Result<(), String> {
    stored_header(store)?;
    let password = prompt_secret("Master password: ")?;
    show_recovery_key(&new_recovery_key(store, &password)?)?;
    println!("The old recovery key no longer works. {OTHER_COMPUTERS}");
    Ok(())
}

pub(crate) fn prompt_secret(prompt: &str) -> Result<SecretString, String> {
    eprint!("{prompt}");
    let _ = io::stderr().flush();
    enable_raw_mode().map_err(|e| format!("terminal error: {e}"))?;
    let mut buf = String::new();
    let res = loop {
        match event::read() {
            Ok(Event::Key(KeyEvent {
                code,
                modifiers,
                kind: KeyEventKind::Press,
                ..
            })) => match code {
                KeyCode::Enter => break Ok(()),
                KeyCode::Char('c') if modifiers.contains(KeyModifiers::CONTROL) => {
                    break Err("cancelled".to_owned());
                }
                KeyCode::Backspace => {
                    buf.pop();
                }
                KeyCode::Char(c) => buf.push(c),
                _ => {}
            },
            Ok(_) => {}
            Err(e) => break Err(format!("input error: {e}")),
        }
    };
    let _ = disable_raw_mode();
    eprintln!();
    res?;
    Ok(SecretString::from(buf))
}

#[cfg(unix)]
async fn run_agent(index: &VaultIndex, socket: Option<PathBuf>) -> Result<(), String> {
    let ring = AgentKeyRing::new();
    let mut loaded = 0usize;
    for (_, cred) in index.credentials() {
        if let CredentialSecret::PrivateKey {
            private_key,
            passphrase,
            ..
        } = &cred.secret
            && ring
                .add_pem_key(cred.label.as_str(), private_key, passphrase.as_ref())
                .is_ok()
        {
            loaded += 1;
        }
    }
    let sock_path = match socket {
        Some(path) => path,
        None => core_platform::runtime_dir()
            .map_err(|e| format!("no private folder for the socket: {e}"))?
            .join("ssh-agent.sock"),
    };
    let server = SshAgentServer::bind(sock_path, ring.clone(), None)
        .map_err(|e| format!("failed to start SSH agent: {e}"))?;
    println!("export SSH_AUTH_SOCK={}", server.socket_path().display());
    eprintln!("acorn-tui agent serving {loaded} vault key(s). Press Ctrl+C to stop.");
    let _ = tokio::signal::ctrl_c().await;
    ring.clear();
    drop(server);
    Ok(())
}

#[cfg(not(unix))]
async fn run_agent(_index: &VaultIndex, _socket: Option<PathBuf>) -> Result<(), String> {
    Err("the built-in SSH agent isn't available on Windows yet".into())
}

fn sync_failed(e: &SyncError) -> String {
    match e {
        SyncError::RollbackDetected { .. } => format!(
            "{e}.\nSomeone may have put back an older copy. Nothing was changed. \
             To use the folder anyway, add --accept-older; newer items here are kept and sent again."
        ),
        SyncError::ManyDeletions { .. } => format!(
            "{e}, because another computer deleted them. Nothing was changed. \
             If that is right, add --accept-deletions."
        ),
        e => format!("sync failed: {e}"),
    }
}

fn say_synced(r: &SyncReport) {
    println!("Synced: sent {}, received {}.", r.sent, r.received);
    for line in remarks(r) {
        println!("{line}");
    }
    if r.computers.iter().filter(|c| !c.missing).count() > 1 {
        println!("Computers that sync this vault, and when each last wrote:");
        for c in r.computers.iter().filter(|c| !c.missing) {
            println!("  {}", about_computer(c, Timestamp::now()));
        }
    }
}

fn about_computer(c: &SyncComputer, now: Timestamp) -> String {
    let name = c.name.as_deref().map_or("no name".into(), printable);
    let days = c.wrote_at.map(|at| (now.0 - at.0).max(0) / 86_400_000);
    let when = match days {
        None => "unknown".to_owned(),
        Some(0) => "in the last 24 hours".to_owned(),
        Some(1) => "1 day ago".to_owned(),
        Some(n) => format!("{n} days ago"),
    };
    let this = if c.is_this { " (this one)" } else { "" };
    format!("{name}{this}: {when}")
}

async fn sync_server(
    store: &VaultStore,
    unlocked: &UnlockedVault,
    session: &Session,
    folder: &str,
    accept: Accept,
) -> Result<SyncReport, String> {
    let id = unlocked.vault_id();
    let mut there = RemoteFolder::new(folder).map_err(|e| e.to_string())?;
    let sftp = SftpClient::open(session).await.map_err(|e| e.to_string())?;
    let contents = there.read(&sftp, id).await.map_err(|e| e.to_string())?;
    let outgoing = merge_folder(store, unlocked, contents, accept).map_err(|e| sync_failed(&e))?;
    let written = there.write(&sftp, &outgoing, id).await.map_err(not_sent);
    outgoing.finish(store, written).map_err(|e| sync_failed(&e))
}

fn not_sent(e: core_sync_ssh::RemoteError) -> SyncError {
    std::io::Error::other(e.to_string()).into()
}

async fn run_join_server(store: &VaultStore, target: &str, folder: &str) -> Result<(), String> {
    no_vault_yet(store)?;
    let mut there = RemoteFolder::new(folder).map_err(|e| e.to_string())?;
    let session = connect::sign_in_without_vault(target).await?;
    let sftp = SftpClient::open(&session)
        .await
        .map_err(|e| e.to_string())?;
    let found = there.vaults(&sftp).await.map_err(|e| e.to_string())?;
    let vault = choose_vault(&found)?;
    let password = ask_for_vault(vault)?;
    let contents = there
        .read(&sftp, vault.id)
        .await
        .map_err(|e| e.to_string())?;
    let (_, _, outgoing) = join_contents(store, contents, vault.id, &password)
        .map_err(|e| format!("not opened: {e}"))?;
    let written = there.write(&sftp, &outgoing, vault.id).await;
    let report = outgoing.finish_join(store, written.map_err(not_sent));
    let _ = session.disconnect().await;
    say_joined(&report);
    Ok(())
}

/// What the user should know about a sync, besides the numbers.
fn remarks(r: &SyncReport) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(why) = &r.not_written {
        lines.push(format!(
            "The folder could not be written: {}. The next sync tries again.",
            printable(why)
        ));
    }
    if r.password_changed {
        lines.push("The master password set on another computer now applies here.".into());
    }
    if r.recovery_changed {
        lines.push("The recovery key made on another computer now applies here.".into());
    }
    let missing = r.computers.iter().filter(|c| c.missing).count();
    if missing > 0 {
        lines.push(format!(
            "{missing} computer(s) synced here before, and their files are missing or can't be read. That is \
             normal after moving the folder, or while files still arrive. Otherwise somebody may be \
             holding back changes. If you don't use them any more, add --forget-missing."
        ));
    }
    if r.conflicts > 0 {
        lines.push(format!(
            "{} item(s) were changed on two devices. The older version was kept as \"… (other device)\".",
            r.conflicts
        ));
    }
    // The damaged files are among the ignored ones.
    let others = r.ignored_files.saturating_sub(r.damaged.len());
    if others > 0 {
        lines.push(format!(
            "{others} other file(s) in the folder were left alone."
        ));
    }
    if !r.damaged.is_empty() {
        lines.push(
            "Damaged file(s), skipped. A computer that has the item writes it again when it syncs:"
                .into(),
        );
        lines.extend(
            r.damaged
                .iter()
                .map(|name| format!("  {}", printable(name))),
        );
    }
    if !r.repaired.is_empty() {
        lines.push("Damaged file(s), written again from here:".into());
        lines.extend(
            r.repaired
                .iter()
                .map(|name| format!("  {}", printable(name))),
        );
    }
    lines
}

/// Whoever can write to the folder chooses the names in it, so they must not steer the terminal.
fn printable(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            c if c.is_control() || core_ssh::is_misleading(c) => '\u{fffd}',
            c => c,
        })
        .collect()
}

/// An error can hold words of the server.
fn printable_lines(text: &str) -> String {
    let lines: Vec<_> = text.lines().map(printable).collect();
    lines.join("\n")
}

fn no_vault_yet(store: &VaultStore) -> Result<(), String> {
    if store.list_vaults().map_err(|e| e.to_string())?.is_empty() {
        Ok(())
    } else {
        Err("this computer already has a vault".into())
    }
}

fn run_join(store: &VaultStore, folder: &Path) -> Result<(), String> {
    no_vault_yet(store)?;
    let found = vaults_in_folder(folder).map_err(|e| format!("can't read the folder: {e}"))?;
    let vault = choose_vault(&found)?;
    let password = ask_for_vault(vault)?;
    let (_, _, r) =
        join_vault(store, folder, vault.id, &password).map_err(|e| format!("not opened: {e}"))?;
    say_joined(&r);
    Ok(())
}

fn choose_vault(found: &[VaultInfo]) -> Result<&VaultInfo, String> {
    match found {
        [] => Err("there is no synced vault in that folder".into()),
        [only] => Ok(only),
        several => {
            for (n, v) in several.iter().enumerate() {
                eprintln!("  {}. {}", n + 1, printable(v.name.as_str()));
            }
            eprint!("Which vault? [1-{}]: ", several.len());
            let _ = io::stderr().flush();
            let mut answer = String::new();
            io::stdin()
                .read_line(&mut answer)
                .map_err(|e| format!("failed to read the answer: {e}"))?;
            let n: usize = answer.trim().parse().map_err(|_| "not a number")?;
            n.checked_sub(1)
                .and_then(|n| several.get(n))
                .ok_or_else(|| "no such vault".into())
        }
    }
}

fn ask_for_vault(vault: &VaultInfo) -> Result<SecretString, String> {
    prompt_secret(&format!(
        "Master password of vault '{}': ",
        printable(vault.name.as_str())
    ))
}

fn say_joined(r: &SyncReport) {
    println!("Vault opened with {} item(s).", r.received);
    for line in remarks(r) {
        println!("{line}");
    }
}

async fn run_tui(
    vault_path: &Path,
    store: &VaultStore,
    unlocked: &UnlockedVault,
    index: &mut VaultIndex,
) -> Result<(), String> {
    let mut app = TuiApp::from_index(index);
    let (prefs, problems) = Prefs::load(core_platform::config_dir().as_deref());
    app.prefs = prefs;
    if !problems.is_empty() {
        app.status_message = format!("tui.json: {}.", problems.join("; "));
    }

    loop {
        let action = run_tui_loop(&mut app)?;
        match action {
            TuiAction::Quit | TuiAction::Lock => return Ok(()),
            TuiAction::ConnectHost(id) => {
                if let Err(e) =
                    connect::run_connect(store, unlocked, index, &id.to_string(), None).await
                {
                    app.status_message = format!("Error: {}", printable(&e));
                } else {
                    app.status_message = "Session closed cleanly.".into();
                }
            }
            TuiAction::LaunchExternal(id) => {
                app.status_message = match launch_external(vault_path, index, id) {
                    Ok(terminal) => format!("Opened in {}.", terminal.label()),
                    Err(e) => format!("Error: {}", printable(&e)),
                };
            }
        }
    }
}

/// Open a host in its preferred terminal, or in Kitty if it is installed.
fn launch_external(
    vault_path: &Path,
    index: &VaultIndex,
    id: core_domain::ItemId,
) -> Result<ExternalTerminal, String> {
    let (_, host) = index.host(id).ok_or("host not found")?;
    let terminal = match &host.preferred_terminal {
        Some(chosen) => ExternalTerminal::from_id(chosen),
        None => detect_terminals()
            .into_iter()
            .find(|t| t.available && t.id == ExternalTerminal::Kitty)
            .map_or(ExternalTerminal::System, |t| t.id),
    };
    // The new terminal starts in another folder.
    let vault = std::path::absolute(vault_path).map_err(|e| e.to_string())?;
    let spec = LaunchSpec {
        title: host.label.to_string(),
        program: std::env::current_exe().map_err(|e| e.to_string())?,
        args: vec![
            "--vault".into(),
            vault.into_os_string(),
            "connect".into(),
            id.to_string().into(),
        ],
        color: host.environment.tab_color(),
    };
    launch(terminal, &spec).map_err(|e| e.to_string())?;
    Ok(terminal)
}

fn run_tui_loop(app: &mut TuiApp) -> Result<TuiAction, String> {
    enable_raw_mode().map_err(|e| format!("raw mode: {e}"))?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).map_err(|e| format!("alt screen: {e}"))?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).map_err(|e| format!("terminal: {e}"))?;

    let action = browse(&mut terminal, app, event::read);

    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    let _ = terminal.show_cursor();
    action
}

/// Rows for Page Up and Page Down.
const PAGE: isize = 10;

/// Draw, then sleep until something happens. Nothing on the screen changes by itself.
fn browse<B: Backend>(
    terminal: &mut Terminal<B>,
    app: &mut TuiApp,
    mut next_event: impl FnMut() -> io::Result<Event>,
) -> Result<TuiAction, String> {
    loop {
        terminal
            .draw(|f| ui::draw(f, app))
            .map_err(|e| format!("draw: {e}"))?;
        let Event::Key(key) = next_event().map_err(|e| format!("read: {e}"))? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        let pressed = Key::from_event(key);
        if pressed.is_ctrl('c') {
            return Ok(TuiAction::Quit);
        }
        app.status_message.clear(); // It was about what happened before.
        let action = if app.overlay.is_some() {
            app.overlay_key(key.code, pressed)
        } else if app.searching {
            search_key(app, key.code, pressed)
        } else {
            app.prefs.keymap.action(pressed)
        };
        if let Some(done) = action.and_then(|a| perform(app, a)) {
            return Ok(done);
        }
    }
}

/// A key while a search is being typed. Keys that move work there too.
fn search_key(app: &mut TuiApp, code: KeyCode, key: Key) -> Option<Action> {
    match code {
        KeyCode::Enter => app.searching = false,
        KeyCode::Esc => return Some(Action::ShowAll),
        KeyCode::Backspace => {
            let mut query = app.search_query.clone();
            query.pop();
            app.set_search(query);
        }
        _ if key.is_ctrl('u') => app.set_search(String::new()),
        _ => {
            if let Some(c) = key.is_char() {
                app.set_search(format!("{}{c}", app.search_query));
            } else {
                return app.prefs.keymap.action(key).filter(|a| {
                    use Action::{Down, First, Last, PageDown, PageUp, Up};
                    matches!(a, Down | Up | PageDown | PageUp | First | Last)
                });
            }
        }
    }
    None
}

/// Do it. Gives something back when the list has to be left for it.
fn perform(app: &mut TuiApp, action: Action) -> Option<TuiAction> {
    match action {
        Action::Connect => return app.selected_host_id().map(TuiAction::ConnectHost),
        Action::OwnWindow => return app.selected_host_id().map(TuiAction::LaunchExternal),
        Action::Quit => return Some(TuiAction::Quit),
        Action::Lock => return Some(TuiAction::Lock),
        Action::Down => app.move_down(),
        Action::Up => app.move_up(),
        Action::PageDown => app.move_by(PAGE),
        Action::PageUp => app.move_by(-PAGE),
        Action::First => app.move_by(isize::MIN),
        Action::Last => app.move_by(isize::MAX),
        Action::NextTab => app.next_tab(),
        Action::PrevTab => app.prev_tab(),
        Action::Hosts => app.show_tab(ActiveTab::Hosts),
        Action::Snippets => app.show_tab(ActiveTab::Snippets),
        Action::Tunnels => app.show_tab(ActiveTab::Tunnels),
        Action::Health => app.show_tab(ActiveTab::Health),
        Action::Search => app.searching = true,
        Action::ShowAll => {
            app.searching = false;
            app.set_search(String::new());
        }
        Action::Details => app.toggle_details(),
        Action::Themes => app.open_themes(),
        Action::Options => app.overlay = Some(Overlay::Options { selected: 0 }),
        Action::Help => app.overlay = Some(Overlay::Help(crate::overlay::Picker::default())),
    }
    None
}

fn run_known_hosts(
    store: &VaultStore,
    unlocked: &UnlockedVault,
    index: &mut VaultIndex,
    remove: Option<String>,
) -> Result<(), String> {
    if let Some(target) = remove {
        let (match_host, match_port): (&str, Option<u16>) = match target.rsplit_once(':') {
            Some((h, p)) if p.parse::<u16>().is_ok() => (h, p.parse::<u16>().ok()),
            _ => (target.as_str(), None),
        };
        let to_remove: Vec<_> = index
            .known_hosts()
            .filter(|(_, kh)| {
                kh.pattern.eq_ignore_ascii_case(match_host)
                    && match_port.is_none_or(|p| kh.port.get() == p)
            })
            .map(|(m, _)| *m)
            .collect();
        if to_remove.is_empty() {
            return Err(format!("no trusted host key matched '{target}'"));
        }
        for meta in to_remove {
            store
                .delete_item(unlocked.vault_id(), &meta)
                .map_err(|e| format!("failed to delete known host: {e}"))?;
            index.remove(meta.id);
        }
        println!("Removed trusted host key(s) for '{target}'.");
        return Ok(());
    }

    let entries: Vec<_> = index.known_hosts().collect();
    if entries.is_empty() {
        println!("No trusted host keys in vault.");
    } else {
        for (_, kh) in entries {
            let preview = kh.public_key.get(..24).unwrap_or(&kh.public_key);
            println!(
                "{}:{}  {}  {preview}...",
                kh.pattern,
                kh.port.get(),
                kh.algorithm
            );
        }
    }
    Ok(())
}

fn run_import_config(
    store: &VaultStore,
    unlocked: &UnlockedVault,
    index: &mut VaultIndex,
    path: Option<PathBuf>,
) -> Result<(), String> {
    let home = core_platform::home();
    let cfg_path = match path {
        Some(p) => p,
        None => {
            let h = home
                .as_deref()
                .ok_or_else(|| "no home folder found; pass the path of an ssh_config".to_owned())?;
            default_config_path(h)
        }
    };
    let opts = ParseOptions {
        home_dir: home,
        local_user: std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .ok(),
        ..ParseOptions::default()
    };
    let parsed = load_ssh_config(&cfg_path, &StdConfigFs, &opts)
        .map_err(|e| format!("failed to parse {}: {e}", cfg_path.display()))?;
    let resolved = parsed.resolve_all();
    for w in &resolved.warnings {
        eprintln!("skipped {w}");
    }
    let (domain_hosts, dom_warnings) = resolved.to_domain();
    for w in &dom_warnings {
        eprintln!("skipped {w}");
    }
    let existing: Vec<_> = index.hosts().map(|(m, h)| (m.id, h.clone())).collect();
    let plan = plan_import(&domain_hosts, &existing);
    for w in &plan.warnings {
        eprintln!("skipped {w}");
    }
    let mut imported = 0usize;
    for (id, host) in plan.hosts {
        let mut meta = ItemMeta::new(unlocked.vault_id(), ItemKind::Host);
        meta.id = id;
        let payload = ItemPayload::Host(host);
        store
            .put_item(unlocked, &meta, &payload)
            .map_err(|e| format!("failed to store host: {e}"))?;
        index.insert(meta, payload);
        imported += 1;
    }
    println!("Imported {imported} host(s) from {}.", cfg_path.display());
    if plan.already_present > 0 {
        println!("{} already in the vault.", plan.already_present);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use core_vault::unlock_with_recovery;
    use ratatui::backend::TestBackend;

    use super::*;

    #[test]
    fn an_error_keeps_its_lines_and_cannot_steer_the_terminal() {
        assert_eq!(
            printable_lines("sync failed\r\n\u{1b}]0;x\u{7}\u{202e}gnp.exe"),
            "sync failed\n\u{fffd}]0;x\u{fffd}\u{fffd}gnp.exe"
        );
    }

    #[test]
    fn a_computer_is_listed_with_its_name_and_when_it_wrote() {
        let now = Timestamp(10 * 86_400_000);
        let mut c = SyncComputer {
            name: Some("lap\u{1b}top".into()),
            wrote_at: Some(Timestamp(now.0 - 1000)),
            is_this: true,
            missing: false,
        };
        let said = about_computer(&c, now);
        assert_eq!(said, "lap\u{fffd}top (this one): in the last 24 hours");
        c.is_this = false;
        c.name = None;
        c.wrote_at = Some(Timestamp(7 * 86_400_000));
        assert_eq!(about_computer(&c, now), "no name: 3 days ago");
    }

    #[test]
    fn damaged_files_are_named_and_an_unwritten_folder_is_mentioned() {
        assert!(remarks(&SyncReport::default()).is_empty());
        let said = remarks(&SyncReport {
            ignored_files: 3,
            damaged: vec!["items/a.json".into(), "items/\u{1b}[2Jb.json".into()],
            repaired: vec!["items/c.json".into()],
            not_written: Some("read-only file system".into()),
            ..Default::default()
        })
        .join("\n");
        assert!(
            said.contains("could not be written: read-only file system"),
            "{said}"
        );
        assert!(
            said.contains("1 other file(s)"),
            "damaged ones count once: {said}"
        );
        for name in ["items/a.json", "items/c.json", "b.json"] {
            assert!(said.contains(name), "{said}");
        }
        assert!(
            !said.contains('\u{1b}'),
            "a file name must not steer the terminal"
        );
    }

    fn secret(text: &str) -> SecretString {
        SecretString::from(text)
    }

    #[test]
    fn a_new_vault_is_as_strong_as_the_desktop_apps() {
        let store = VaultStore::open_in_memory().unwrap();
        new_vault(&store, &secret("first password")).unwrap();
        assert_eq!(stored_header(&store).unwrap().kdf, KdfParams::default());
    }

    #[test]
    fn the_password_and_the_recovery_key_are_replaced_and_the_old_ones_stop_working() {
        // Weak at first, because every use of a strong password takes seconds in a debug build.
        let store = VaultStore::open_in_memory().unwrap();
        let id = VaultId::new();
        let (header, _, first_key) =
            create_vault(id, &secret("first password"), KdfParams::owasp_floor()).unwrap();
        let info = VaultInfo {
            id,
            name: Label::new("Personal").unwrap(),
            created_at: Timestamp::now(),
        };
        store.create_vault(&info, &header).unwrap();
        let stored = || stored_header(&store).unwrap();
        let second = secret("second password");

        assert!(change_password(&store, &secret("a wrong one"), &second).is_err());
        assert!(new_recovery_key(&store, &secret("a wrong one")).is_err());
        assert_eq!(stored(), header, "a refused change must change nothing");

        let second_key = new_recovery_key(&store, &secret("first password")).unwrap();
        assert!(unlock_with_recovery(&stored(), &second_key).is_ok());
        assert!(unlock_with_recovery(&stored(), &first_key).is_err());

        // Forgotten password: the recovery key sets another one.
        change_password(&store, &second_key.to_crockford(), &second).unwrap();
        assert!(unlock_with_password(&stored(), &second).is_ok());
        assert!(unlock_with_password(&stored(), &secret("first password")).is_err());
    }

    #[test]
    fn the_screen_is_drawn_once_per_event_and_never_while_waiting() {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let mut app = TuiApp::from_index(&VaultIndex::default());
        let key = |c| Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        let mut events = vec![key('q'), Event::Resize(80, 24), key('j')];
        let action = browse(&mut terminal, &mut app, || {
            std::thread::sleep(std::time::Duration::from_millis(250));
            Ok(events.pop().unwrap())
        });
        assert_eq!(action, Ok(TuiAction::Quit));
        assert_eq!(terminal.get_frame().count(), 3);
    }

    #[test]
    fn themes_are_tried_on_and_kept_or_put_back() {
        let mut app = TuiApp::from_index(&VaultIndex::default());
        let plain = |code| (code, KeyModifiers::NONE);
        let typed = |s: &'static str| s.chars().map(move |c| plain(KeyCode::Char(c)));
        let theme = |app: &TuiApp| app.prefs.settings.theme.clone();

        let mut keys: Vec<_> = typed("tpolar").collect();
        assert!(press(&mut app, &keys).is_err());
        assert_eq!(theme(&app), "Polar night");
        assert!(press(&mut app, &[plain(KeyCode::Esc)]).is_err());
        assert_eq!(
            (theme(&app).as_str(), app.overlay.is_none()),
            (prefs::TERMINAL, true)
        );

        keys.push(plain(KeyCode::Enter));
        keys.extend(typed("q"));
        assert_eq!(press(&mut app, &keys), Ok(TuiAction::Quit));
        assert_eq!(theme(&app), "Polar night");
    }

    #[test]
    fn the_cheat_sheet_shows_own_keys_and_does_what_is_chosen() {
        let mut app = TuiApp::from_index(&VaultIndex::default());
        let own = [("quit".to_owned(), vec!["ctrl+q".to_owned()])].into();
        app.prefs.keymap = keys::Keymap::with(&own).0;
        let quit = app.help_rows("quit").into_iter().find(|r| r.what == "Quit");
        assert_eq!(quit.map(|r| r.keys), Some("Ctrl+Q".to_owned()));

        // Typing narrows it, also with letters that are keys elsewhere.
        let plain = |code| (code, KeyModifiers::NONE);
        let mut keys: Vec<_> = "?tunnels"
            .chars()
            .map(|c| plain(KeyCode::Char(c)))
            .collect();
        keys.push(plain(KeyCode::Enter));
        assert!(press(&mut app, &keys).is_err());
        assert_eq!((app.tab, app.overlay.is_none()), (ActiveTab::Tunnels, true));
        // The same key opens and closes it.
        assert!(
            press(
                &mut app,
                &[plain(KeyCode::Char('?')), plain(KeyCode::Char('?'))]
            )
            .is_err()
        );
        assert_eq!(app.overlay, None);
    }

    #[test]
    fn options_change_at_once() {
        let mut app = TuiApp::from_index(&VaultIndex::default());
        let plain = |code| (code, KeyModifiers::NONE);
        let keys = [
            KeyCode::Char('o'),
            KeyCode::Down,
            KeyCode::Right,
            KeyCode::Right,
        ];
        assert!(press(&mut app, &keys.map(plain)).is_err());
        assert_eq!(app.prefs.settings.borders, prefs::Borders::Thick);
        let keys = [KeyCode::Left, KeyCode::Up, KeyCode::Left, KeyCode::Esc];
        assert!(press(&mut app, &keys.map(plain)).is_err());
        assert_eq!(app.prefs.settings.borders, prefs::Borders::Plain);
        assert_eq!(
            app.prefs.settings.theme,
            app.prefs.themes.last().unwrap().name
        );
        assert_eq!(app.overlay, None);
    }

    /// What pressing these keys one after the other leads to.
    fn press(app: &mut TuiApp, keys: &[(KeyCode, KeyModifiers)]) -> Result<TuiAction, String> {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let mut keys = keys.iter();
        browse(&mut terminal, app, || {
            let (code, with) = keys
                .next()
                .ok_or_else(|| io::Error::other("no more keys"))?;
            Ok(Event::Key(KeyEvent::new(*code, *with)))
        })
    }

    #[test]
    fn a_search_can_be_moved_in_kept_and_left_and_ctrl_c_always_quits() {
        let host = |label: &str| {
            let h = core_domain::Host::new(
                Label::new(label).unwrap(),
                core_domain::Hostname::new("h.example").unwrap(),
            );
            let meta = ItemMeta::new(VaultId::new(), core_domain::ItemKind::Host);
            (meta, core_domain::ItemPayload::Host(h))
        };
        let items = vec![host("web-1"), host("web-2"), host("zeta")];
        let second = items[1].0.id;
        let mut app = TuiApp::from_index(&VaultIndex::from_items(items));
        let plain = |code| (code, KeyModifiers::NONE);
        let ctrl = |c| (KeyCode::Char(c), KeyModifiers::CONTROL);
        let typed = |s: &'static str| s.chars().map(move |c| plain(KeyCode::Char(c)));

        // Arrows choose while typing, Enter keeps the result, the next one connects.
        let mut keys: Vec<_> = typed("/web").collect();
        keys.extend([KeyCode::Down, KeyCode::Enter, KeyCode::Enter].map(plain));
        assert_eq!(press(&mut app, &keys), Ok(TuiAction::ConnectHost(second)));
        assert_eq!(app.search_query, "web");

        // Esc brings all hosts back, also after the search was finished.
        assert!(press(&mut app, &[plain(KeyCode::Esc)]).is_err());
        assert_eq!((app.search_query.as_str(), app.current_len()), ("", 3));

        // Windows reports AltGr, which many keyboards need for @, as Ctrl and Alt.
        let alt_gr = KeyModifiers::CONTROL | KeyModifiers::ALT;
        let keys = [plain(KeyCode::Char('/')), (KeyCode::Char('@'), alt_gr)];
        assert!(press(&mut app, &keys).is_err());
        assert_eq!(app.search_query, "@");
        assert!(press(&mut app, &[plain(KeyCode::Esc)]).is_err());

        // Ctrl with a letter is not text.
        let mut keys: Vec<_> = typed("/zeta").collect();
        keys.push(ctrl('u'));
        keys.push(ctrl('c'));
        assert_eq!(press(&mut app, &keys), Ok(TuiAction::Quit));
        assert_eq!(app.search_query, "");
    }
}
