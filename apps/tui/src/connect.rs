//! Raw TTY SSH passthrough for `acorn-tui connect <target>`.
//!
//! Enforces strict host-key verification (prompts on first-seen, hard-fails on mismatch or
//! revoked keys), resolves multi-hop ProxyJump chains from the vault, and streams raw PTY
//! bytes + terminal resize events directly between the user's terminal and `core-ssh`.

use std::collections::BTreeSet;
use std::io::{self, BufRead, Write};

use core_domain::{
    Host, Hostname, ItemId, ItemKind, ItemMeta, ItemPayload, KnownHost, QuickConnect, Timestamp,
    Username, first_proxy,
};
use core_ssh::{
    AuthMethod, AuthPromptRequest, AuthPrompter, ConnectError, ConnectTarget, HostKeyDecision,
    HostKeyRejection, JumpHop, KnownHostsFile, PromptFuture, PtyRequest, Session, ShellEvent,
    SshConfig, TrustSnapshot, connect_interactive,
};
use core_store::{VaultIndex, VaultStore};
use core_vault::UnlockedVault;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};
use secrecy::SecretString;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Asks for passwords and one-time codes on the controlling terminal.
struct TtyPrompter;

impl AuthPrompter for TtyPrompter {
    fn prompt(&self, request: AuthPromptRequest) -> PromptFuture<'_> {
        Box::pin(async move {
            // Terminal input blocks; keep the SSH transport running meanwhile.
            tokio::task::spawn_blocking(move || ask_on_tty(&request).ok())
                .await
                .ok()
                .flatten()
        })
    }
}

fn ask_on_tty(request: &AuthPromptRequest) -> Result<Vec<SecretString>, String> {
    if request.attempt > 1 {
        eprintln!("That was not accepted. Try again.");
    }
    for text in [&request.title, &request.instructions] {
        if !text.is_empty() {
            eprintln!("{text}");
        }
    }
    request
        .fields
        .iter()
        .map(|field| {
            let prompt = prompt_text(request, &field.label);
            if field.echo {
                eprint!("{prompt}");
                let _ = io::stderr().flush();
                let mut line = String::new();
                match io::stdin().lock().read_line(&mut line) {
                    Ok(n) if n > 0 => Ok(SecretString::from(line.trim_end_matches(['\r', '\n']))),
                    _ => Err("input closed".to_owned()),
                }
            } else {
                crate::prompt_secret(&prompt)
            }
        })
        .collect()
}

/// `(user@host) Label: `, so it is always clear which server is asking.
fn prompt_text(request: &AuthPromptRequest, label: &str) -> String {
    let label = label.trim_end_matches([':', ' ']);
    let port = match request.port.get() {
        22 => String::new(),
        p => format!(":{p}"),
    };
    format!(
        "({}@{}{port}) {label}: ",
        request.username.as_str(),
        request.host.as_str()
    )
}

/// Sign in to a server of the vault, or to `user@host[:port]`. A key seen for the first time is
/// asked about and kept in the vault.
///
/// # Errors
/// Returns a human-readable error message on connection, auth, or host-key failure.
pub async fn sign_in(
    store: &VaultStore,
    unlocked: &UnlockedVault,
    index: &mut VaultIndex,
    target_str: &str,
    address: Option<&str>,
) -> Result<Session, String> {
    let (mut target, config, on_the_way) = resolve_target(index, target_str)?;
    if let Some(address) = address {
        target.host = address_of(&target.host, &on_the_way, address)?;
    }
    loop {
        let known = index.known_hosts().map(|(_, k)| k.clone()).collect();
        let trust = TrustSnapshot::new(known, user_known_hosts()).with_addresses_of(&on_the_way);
        match connect_interactive(&target, &trust, &config, &TtyPrompter).await {
            Ok(session) => return Ok(session),
            Err(ConnectError::HostKeyRejected(rej)) => {
                let meta = ItemMeta::new(unlocked.vault_id(), ItemKind::KnownHost);
                let payload = ItemPayload::KnownHost(ask_about_key(&rej, "save to vault")?);
                store
                    .put_item(unlocked, &meta, &payload)
                    .map_err(|e| format!("failed to save known host: {e}"))?;
                index.insert(meta, payload);
            }
            Err(e) => return Err(format!("SSH connection failed: {e}")),
        }
    }
}

/// Sign in to `user@host[:port]` on a computer that has no vault yet.
///
/// # Errors
/// As [`sign_in`].
pub async fn sign_in_without_vault(target_str: &str) -> Result<Session, String> {
    let (target, config, _) = resolve_target(&VaultIndex::default(), target_str)?;
    let mut trusted = Vec::new();
    loop {
        let trust = TrustSnapshot::new(trusted.clone(), user_known_hosts());
        match connect_interactive(&target, &trust, &config, &TtyPrompter).await {
            Ok(session) => return Ok(session),
            Err(ConnectError::HostKeyRejected(rej)) => {
                trusted.push(ask_about_key(&rej, "go on")?);
            }
            Err(e) => return Err(format!("SSH connection failed: {e}")),
        }
    }
}

/// What `ssh` knows on this computer. A server known there isn't new, and its key can't change
/// unnoticed. Read only.
fn user_known_hosts() -> KnownHostsFile {
    core_platform::home().map_or_else(KnownHostsFile::empty, |home| {
        KnownHostsFile::load(&home.join(".ssh").join("known_hosts"))
    })
}

/// Only a key of an unknown server can be accepted here. One that changed never is.
fn ask_about_key(rej: &HostKeyRejection, then: &str) -> Result<KnownHost, String> {
    match &rej.decision {
        HostKeyDecision::Unknown {
            algorithm,
            fingerprint,
        } => {
            eprintln!(
                "\nHost key verification required for {}:{}",
                rej.host,
                rej.port.get()
            );
            eprintln!("  Algorithm:   {algorithm}");
            eprintln!("  Fingerprint: {fingerprint}");
            eprint!("Trust this host key and {then}? [yes/no]: ");
            let _ = io::stderr().flush();
            let mut answer = String::new();
            io::stdin()
                .lock()
                .read_line(&mut answer)
                .map_err(|e| format!("failed to read confirmation: {e}"))?;
            if !answer.trim().eq_ignore_ascii_case("yes") {
                return Err("connection aborted: host key was not trusted".into());
            }
            rej.into_trusted_known_host(Timestamp::now())
                .map_err(|e| format!("invalid known host: {e}"))?
                .ok_or_else(|| "connection aborted: host key was not trusted".into())
        }
        HostKeyDecision::Mismatch {
            known_fingerprints,
            presented_fingerprint,
            ..
        } => Err(format!(
            "SECURITY BLOCK: HOST KEY MISMATCH for {}:{}!\n  Expected:  {}\n  Presented: {presented_fingerprint}\nConnection refused. Remove the old key from your vault explicitly if rotation was intentional.",
            rej.host,
            rej.port.get(),
            known_fingerprints.join(", ")
        )),
        HostKeyDecision::Revoked { fingerprint } => Err(format!(
            "SECURITY BLOCK: Host key for {}:{} ({fingerprint}) is REVOKED. Connection refused.",
            rej.host,
            rej.port.get()
        )),
        HostKeyDecision::Trusted => Err("unexpected host key decision".into()),
    }
}

/// Resolve a target string (UUID, label, or `user@host[:port]`) and connect with raw TTY.
///
/// # Errors
/// Returns a human-readable error message on connection, auth, or host-key failure.
pub async fn run_connect(
    store: &VaultStore,
    unlocked: &UnlockedVault,
    index: &mut VaultIndex,
    target_str: &str,
    address: Option<&str>,
) -> Result<i32, String> {
    let session = sign_in(store, unlocked, index, target_str, address).await?;

    let (cols, rows) = crossterm::terminal::size().unwrap_or((80, 24));
    #[cfg(not(unix))]
    let mut shown = (cols, rows);
    let shell = session
        .open_shell(PtyRequest {
            term: std::env::var("TERM").unwrap_or_else(|_| "xterm-256color".into()),
            cols: u32::from(cols),
            rows: u32::from(rows),
        })
        .await
        .map_err(|e| format!("failed to open PTY shell: {e}"))?;
    let (writer, mut events) = shell.into_parts();

    enable_raw_mode().map_err(|e| format!("failed to enable raw terminal mode: {e}"))?;
    let mut stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let mut in_buf = [0u8; 4096];
    let mut exit_code = 0i32;

    #[cfg(unix)]
    let mut sigwinch =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::window_change()).ok();

    let loop_result: Result<(), String> = loop {
        #[cfg(unix)]
        let resize_fut = async {
            match sigwinch.as_mut() {
                Some(sig) => {
                    sig.recv().await;
                }
                None => std::future::pending::<()>().await,
            }
        };
        // Windows has no signal for this, so look now and then.
        #[cfg(not(unix))]
        let resize_fut = async {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                let now = crossterm::terminal::size().unwrap_or(shown);
                if now != shown {
                    shown = now;
                    break;
                }
            }
        };

        tokio::select! {
            read_res = stdin.read(&mut in_buf) => {
                match read_res {
                    Ok(0) => break Ok(()),
                    Ok(n) => {
                        if writer.write(&in_buf[..n]).await.is_err() {
                            break Ok(());
                        }
                    }
                    Err(e) => break Err(format!("stdin error: {e}")),
                }
            }
            () = resize_fut => {
                if let Ok((new_cols, new_rows)) = crossterm::terminal::size() {
                    let _ = writer.resize(u32::from(new_cols), u32::from(new_rows)).await;
                }
            }
            ev = events.recv() => {
                match ev {
                    Some(ShellEvent::Data(bytes) | ShellEvent::Stderr(bytes)) => {
                        if let Err(e) = stdout.write_all(&bytes).await {
                            break Err(format!("stdout error: {e}"));
                        }
                        let _ = stdout.flush().await;
                    }
                    Some(ShellEvent::Exit(code)) => {
                        exit_code = code as i32;
                    }
                    Some(ShellEvent::Closed) | None => break Ok(()),
                }
            }
        }
    };

    let _ = disable_raw_mode();
    let _ = session.disconnect().await;
    loop_result?;
    Ok(exit_code)
}

/// Another address of the host whose main one is `main`. Only one that is saved with it: what it
/// signs in with goes there.
fn address_of(
    main: &Hostname,
    on_the_way: &[(ItemId, Host)],
    wanted: &str,
) -> Result<Hostname, String> {
    on_the_way
        .iter()
        .filter(|(_, host)| host.hostname == *main)
        .flat_map(|(_, host)| host.addresses())
        .find(|a| a.as_str().eq_ignore_ascii_case(wanted))
        .cloned()
        .ok_or_else(|| format!("'{wanted}' is not an address of this host"))
}

/// Where to, how, and the saved hosts on the way there.
type Way = (ConnectTarget, SshConfig, Vec<(ItemId, Host)>);

fn resolve_target(index: &VaultIndex, target_str: &str) -> Result<Way, String> {
    // 1. Try UUID lookup
    if let Ok(id) = target_str.parse::<ItemId>()
        && index.host(id).is_some()
    {
        return build_host_target(index, id);
    }

    // 2. Try exact label lookup
    if let Some((meta, _)) = index
        .hosts()
        .find(|(_, h)| h.label.as_str().eq_ignore_ascii_case(target_str))
    {
        return build_host_target(index, meta.id);
    }

    // 3. Fallback to QuickConnect (`user@host[:port]`)
    let qc = QuickConnect::parse(target_str)
        .map_err(|e| format!("host '{target_str}' not found and not a valid quick-connect: {e}"))?;
    let username = qc
        .username
        .or_else(default_username)
        .ok_or_else(|| "no username specified".to_owned())?;
    let target = ConnectTarget {
        host: qc.hostname,
        port: qc.port,
        username,
        auth: vec![AuthMethod::agent()],
        jump_chain: Vec::new(),
    };
    Ok((target, SshConfig::default(), Vec::new()))
}

fn build_host_target(index: &VaultIndex, host_id: ItemId) -> Result<Way, String> {
    let host = &index
        .complete_host(host_id)
        .ok_or_else(|| "host not found".to_owned())?;
    let username =
        resolve_username(host).ok_or_else(|| "host has no username configured".to_owned())?;
    let auth = resolve_auth(index, host);

    let mut visited = BTreeSet::new();
    visited.insert(host_id);
    let mut jump_chain = Vec::new();
    for jump_id in &host.jump_hosts {
        collect_jumps(index, *jump_id, &mut visited, &mut jump_chain)?;
    }

    let target = ConnectTarget {
        host: host.hostname.clone(),
        port: host.port,
        username,
        auth,
        jump_chain,
    };
    let config = SshConfig {
        proxy: first_proxy(host, |id| index.complete_host(id)),
        env: host.env.clone(),
        ..SshConfig::default()
    };
    let on_the_way = visited
        .iter()
        .filter_map(|id| Some((*id, index.complete_host(*id)?)))
        .collect();
    Ok((target, config, on_the_way))
}

fn collect_jumps(
    index: &VaultIndex,
    jump_id: ItemId,
    visited: &mut BTreeSet<ItemId>,
    out: &mut Vec<JumpHop>,
) -> Result<(), String> {
    if !visited.insert(jump_id) {
        return Err("ProxyJump cycle detected in host configuration".into());
    }
    let Some(hop) = index.complete_host(jump_id) else {
        return Err(format!("ProxyJump target {jump_id} not found in vault"));
    };
    for nested in &hop.jump_hosts {
        collect_jumps(index, *nested, visited, out)?;
    }
    let username = resolve_username(&hop)
        .ok_or_else(|| format!("jump host '{}' has no username", hop.label.as_str()))?;
    out.push(JumpHop {
        host: hop.hostname.clone(),
        port: hop.port,
        username,
        auth: resolve_auth(index, &hop),
    });
    Ok(())
}

fn resolve_auth(index: &VaultIndex, host: &Host) -> Vec<AuthMethod> {
    AuthMethod::of_host(
        host.credential
            .map(|id| index.credential(id).map(|(_, c)| c)),
    )
}

/// `host` is a completed one: its username is the one to log in with, if it has any.
fn resolve_username(host: &Host) -> Option<Username> {
    host.username.clone().or_else(default_username)
}

fn default_username() -> Option<Username> {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .ok()
        .and_then(|u| Username::new(u).ok())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use core_domain::{Credential, CredentialSecret, Group, Label, Port, VaultId};
    use core_ssh::{AuthPromptField, AuthPromptKind};

    use super::*;

    #[test]
    fn the_username_saved_on_a_credential_is_used() {
        let vault = VaultId::new();
        let mut index = VaultIndex::default();
        let cred = ItemMeta::new(vault, ItemKind::Credential);
        index.insert(
            cred,
            ItemPayload::Credential(Credential {
                label: Label::new("ops").unwrap(),
                username: Some(Username::new("deploy").unwrap()),
                secret: CredentialSecret::Agent,
                replaces: None,
                newer: core_domain::Newer::default(),
            }),
        );
        let mut host = Host::new(
            Label::new("web").unwrap(),
            Hostname::new("web.example").unwrap(),
        );
        host.username = Some(Username::new("ada").unwrap());
        host.credential = Some(cred.id);
        index.insert(
            ItemMeta::new(vault, ItemKind::Host),
            ItemPayload::Host(host),
        );

        let (target, _, _) = resolve_target(&index, "web").unwrap();
        assert_eq!(target.username.as_str(), "deploy");
    }

    #[test]
    fn a_group_gives_its_hosts_a_username_and_a_way_in() {
        let vault = VaultId::new();
        let mut index = VaultIndex::default();
        let host = |name: &str| Host::new(Label::new(name).unwrap(), Hostname::new(name).unwrap());
        let bastion = ItemMeta::new(vault, ItemKind::Host);
        let mut group = Group::new(Label::new("prod").unwrap());
        group.username = Some(Username::new("deploy").unwrap());
        group.jump_hosts = vec![bastion.id];
        let g = ItemMeta::new(vault, ItemKind::Group);
        index.insert(g, ItemPayload::Group(group));
        let (mut jump, mut web) = (host("bastion"), host("web"));
        jump.group = Some(g.id);
        jump.proxy = Some("socks5://near:1080".parse().unwrap());
        web.group = Some(g.id);
        index.insert(bastion, ItemPayload::Host(jump));
        index.insert(ItemMeta::new(vault, ItemKind::Host), ItemPayload::Host(web));

        let (target, config, _) = resolve_target(&index, "web").unwrap();
        assert_eq!(target.username.as_str(), "deploy");
        assert_eq!(target.jump_chain.len(), 1);
        assert_eq!(target.jump_chain[0].username.as_str(), "deploy");
        assert_eq!(config.proxy.unwrap().to_string(), "socks5://near:1080");
        // The jump host itself is reached directly.
        let (target, _, _) = resolve_target(&index, "bastion").unwrap();
        assert!(target.jump_chain.is_empty());
    }

    #[test]
    fn only_a_saved_address_takes_the_place_of_the_main_one() {
        let mut index = VaultIndex::default();
        let name = |n: &str| Hostname::new(n).unwrap();
        let mut host = Host::new(Label::new("nas").unwrap(), name("nas.lan"));
        host.username = Some(Username::new("me").unwrap());
        host.other_addresses = vec![name("100.64.0.7")];
        index.insert(
            ItemMeta::new(VaultId::new(), ItemKind::Host),
            ItemPayload::Host(host),
        );
        let (target, _, way) = resolve_target(&index, "nas").unwrap();
        let other = |a| address_of(&target.host, &way, a);
        assert_eq!(other("100.64.0.7").unwrap(), name("100.64.0.7"));
        assert_eq!(other("NAS.lan").unwrap(), name("nas.lan"));
        assert!(other("evil.example").is_err());
    }

    #[test]
    fn prompts_name_the_server_that_is_asking() {
        let mut request = AuthPromptRequest {
            host: Hostname::new("bastion.example").unwrap(),
            port: Port::SSH,
            username: Username::new("ada").unwrap(),
            hop: Some(0),
            kind: AuthPromptKind::KeyboardInteractive,
            title: String::new(),
            instructions: String::new(),
            fields: vec![AuthPromptField {
                label: "Verification code:".into(),
                echo: false,
            }],
            attempt: 1,
        };
        assert_eq!(
            prompt_text(&request, "Verification code: "),
            "(ada@bastion.example) Verification code: "
        );
        request.port = Port::new(2222).unwrap();
        assert_eq!(
            prompt_text(&request, "Password"),
            "(ada@bastion.example:2222) Password: "
        );
    }
}
