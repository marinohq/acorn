//! Harness integration tests for `core-ssh`.
//!
//! Runs against the OpenSSH 10.3 test harness containers (`proj-pw`, `proj-key`,
//! `proj-cert`, `proj-rotated`, `proj-bastion`, `proj-internal`). Skips cleanly
//! when `HARNESS_*` environment variables are not set.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use core_domain::{Hostname, KnownHost, KnownHostMarker, Port, Timestamp, Username};
use core_ssh::{
    AuthMethod, AuthPromptRequest, AuthPrompter, ConnectError, ConnectTarget, HostKeyDecision,
    JumpHop, KnownHostsFile, PromptFuture, PtyRequest, ShellEvent, SshConfig, TrustSnapshot,
    connect, connect_interactive_at,
};
use secrecy::SecretString;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;

/// For what comes by itself, however slow the computer is.
const PATIENCE: Duration = Duration::from_secs(30);

/// Never answers a question.
struct Nobody;

impl AuthPrompter for Nobody {
    fn prompt(&self, _: AuthPromptRequest) -> PromptFuture<'_> {
        Box::pin(async { None })
    }
}

struct HarnessEnv {
    key_path: PathBuf,
    cert_path: PathBuf,
    password: String,
    pw_host: Hostname,
    key_host: Hostname,
    cert_host: Hostname,
    rotated_host: Hostname,
    bastion_host: Hostname,
    internal_host: Hostname,
    username: Username,
}

impl HarnessEnv {
    fn from_env() -> Option<Self> {
        let pw_host = std::env::var("HARNESS_PW_HOST").ok()?;
        let key_host = std::env::var("HARNESS_KEY_HOST").ok()?;
        let cert_host = std::env::var("HARNESS_CERT_HOST").ok()?;
        let rotated_host = std::env::var("HARNESS_ROTATED_HOST").ok()?;
        let bastion_host = std::env::var("HARNESS_BASTION_HOST").ok()?;
        let internal_host = std::env::var("HARNESS_INTERNAL_HOST").ok()?;
        let key_path = PathBuf::from(
            std::env::var("HARNESS_KEY").unwrap_or_else(|_| "/harness/id_ed25519".into()),
        );
        let cert_path = PathBuf::from(
            std::env::var("HARNESS_CERT").unwrap_or_else(|_| "/harness/id_ed25519-cert.pub".into()),
        );
        let password =
            std::env::var("HARNESS_PASSWORD").unwrap_or_else(|_| "harness-password".into());

        Some(Self {
            key_path,
            cert_path,
            password,
            pw_host: Hostname::new(pw_host).expect("valid pw host"),
            key_host: Hostname::new(key_host).expect("valid key host"),
            cert_host: Hostname::new(cert_host).expect("valid cert host"),
            rotated_host: Hostname::new(rotated_host).expect("valid rotated host"),
            bastion_host: Hostname::new(bastion_host).expect("valid bastion host"),
            internal_host: Hostname::new(internal_host).expect("valid internal host"),
            username: Username::new("tester").expect("valid username"),
        })
    }

    fn key_pem(&self) -> SecretString {
        let text = std::fs::read_to_string(&self.key_path).expect("read HARNESS_KEY");
        SecretString::from(text)
    }

    fn cert_openssh(&self) -> String {
        std::fs::read_to_string(&self.cert_path).expect("read HARNESS_CERT")
    }
}

macro_rules! require_harness {
    () => {
        match HarnessEnv::from_env() {
            Some(env) => env,
            None => {
                assert!(
                    std::env::var("HARNESS_REQUIRED").ok().as_deref() != Some("1"),
                    "HARNESS_REQUIRED=1 is set, but HARNESS_* environment variables are missing"
                );
                eprintln!("SKIPPED: HARNESS_* environment variables not set");
                return;
            }
        }
    };
}

/// Probe a host with an empty trust snapshot, assert it fails with `Unknown`,
/// and return the resulting `KnownHost` entry ready to trust.
async fn discover_known_host(host: &Hostname, username: &Username) -> KnownHost {
    let target = ConnectTarget {
        host: host.clone(),
        port: Port::SSH,
        username: username.clone(),
        auth: vec![],
        jump_chain: vec![],
    };
    let err = connect(&target, &TrustSnapshot::empty(), &SshConfig::default())
        .await
        .expect_err("first-seen host must be rejected as Unknown");
    match err {
        ConnectError::HostKeyRejected(rej) => {
            assert!(
                matches!(rej.decision, HostKeyDecision::Unknown { .. }),
                "expected Unknown, got {:?}",
                rej.decision
            );
            rej.into_trusted_known_host(Timestamp::now())
                .expect("valid KnownHost")
                .expect("Unknown converts to KnownHost")
        }
        other => panic!("expected HostKeyRejected(Unknown), got {other:?}"),
    }
}

#[tokio::test]
async fn first_seen_unknown_then_trusted_password_auth() {
    let env = require_harness!();
    let kh = discover_known_host(&env.pw_host, &env.username).await;

    let trust = TrustSnapshot::from_vault(vec![kh]);
    let target = ConnectTarget {
        host: env.pw_host.clone(),
        port: Port::SSH,
        username: env.username.clone(),
        auth: vec![AuthMethod::password(SecretString::from(
            env.password.clone(),
        ))],
        jump_chain: vec![],
    };

    let session = connect(&target, &trust, &SshConfig::default())
        .await
        .expect("trusted password connect succeeds");
    let info = session.negotiated_info().expect("negotiated info present");
    assert!(info.strict_kex, "strict-kex must be negotiated");
    assert!(info.quantum_safe(), "{}", info.kex);
    assert!(
        info.host_key_alg.starts_with("ssh-"),
        "{}",
        info.host_key_alg
    );

    let out = session.exec("id -un").await.expect("exec id -un");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "tester");
    assert_eq!(out.exit_status, Some(0));

    // A runaway command is cut off, and the session survives it.
    let second = std::time::Duration::from_secs(1);
    let ok = session
        .exec_bounded("echo hi; exit 3", 100, second * 10)
        .await;
    let ok = ok.expect("bounded exec");
    assert_eq!(
        (ok.stdout.as_slice(), ok.exit_status),
        (&b"hi\n"[..], Some(3))
    );
    let slow = session.exec_bounded("sleep 30", 100, second).await;
    assert!(slow.unwrap_err().to_string().contains("didn't finish"));
    let loud = session.exec_bounded("yes", 10_000, second * 10).await;
    assert!(loud.unwrap_err().to_string().contains("too much"));
    let after = session.exec("true").await.expect("session still works");
    assert_eq!(after.exit_status, Some(0));

    session.disconnect().await.expect("clean disconnect");
}

#[tokio::test]
async fn wrong_password_returns_auth_failed_without_secret() {
    let env = require_harness!();
    let kh = discover_known_host(&env.pw_host, &env.username).await;
    let wrong_pw = "definitely-wrong-secret-pw-777";

    let trust = TrustSnapshot::from_vault(vec![kh]);
    let target = ConnectTarget {
        host: env.pw_host.clone(),
        port: Port::SSH,
        username: env.username.clone(),
        auth: vec![AuthMethod::password(SecretString::from(wrong_pw))],
        jump_chain: vec![],
    };

    let err = connect(&target, &trust, &SshConfig::default())
        .await
        .expect_err("wrong password must fail");
    let disp = err.to_string();
    let dbg = format!("{err:?}");
    assert!(!disp.contains(wrong_pw), "secret leaked in Display: {disp}");
    assert!(!dbg.contains(wrong_pw), "secret leaked in Debug: {dbg}");
    match err {
        ConnectError::AuthFailed { methods_tried } => {
            assert_eq!(methods_tried, vec!["password"]);
        }
        other => panic!("expected AuthFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn private_key_auth_succeeds() {
    let env = require_harness!();
    let kh = discover_known_host(&env.key_host, &env.username).await;

    let trust = TrustSnapshot::from_vault(vec![kh]);
    let target = ConnectTarget {
        host: env.key_host.clone(),
        port: Port::SSH,
        username: env.username.clone(),
        auth: vec![AuthMethod::private_key(env.key_pem(), None)],
        jump_chain: vec![],
    };

    let session = connect(&target, &trust, &SshConfig::default())
        .await
        .expect("key auth succeeds");
    let out = session.exec("id -un").await.expect("exec id -un");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "tester");
    session.disconnect().await.expect("clean disconnect");
}

#[tokio::test]
async fn agent_auth_succeeds_with_ephemeral_ssh_agent() {
    let env = require_harness!();

    // Check if ssh-agent and ssh-add are available.
    let sock_path =
        std::env::temp_dir().join(format!("core-ssh-test-agent-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&sock_path);

    let mut agent_child = match tokio::process::Command::new("ssh-agent")
        .arg("-D")
        .arg("-a")
        .arg(&sock_path)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            eprintln!("SKIPPED: ssh-agent unavailable ({err})");
            return;
        }
    };

    let until = Instant::now() + PATIENCE;
    while !sock_path.exists() && Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let add_status = tokio::process::Command::new("ssh-add")
        .arg(&env.key_path)
        .env("SSH_AUTH_SOCK", &sock_path)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await;

    let added = matches!(add_status, Ok(s) if s.success());
    if !added {
        let _ = agent_child.kill().await;
        let _ = std::fs::remove_file(&sock_path);
        eprintln!("SKIPPED: ssh-add failed to load harness key");
        return;
    }

    let kh = discover_known_host(&env.key_host, &env.username).await;
    let trust = TrustSnapshot::from_vault(vec![kh]);
    let target = ConnectTarget {
        host: env.key_host.clone(),
        port: Port::SSH,
        username: env.username.clone(),
        auth: vec![AuthMethod::agent()],
        jump_chain: vec![],
    };
    let config = SshConfig {
        agent_socket: Some(sock_path.clone()),
        ..SshConfig::default()
    };

    let res = connect(&target, &trust, &config).await;
    let _ = agent_child.kill().await;
    let _ = agent_child.wait().await;
    let _ = std::fs::remove_file(&sock_path);

    let session = res.expect("agent auth succeeds");
    let out = session.exec("id -un").await.expect("exec id -un");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "tester");
    session.disconnect().await.expect("clean disconnect");
}

#[tokio::test]
async fn user_certificate_auth_succeeds() {
    let env = require_harness!();
    let kh = discover_known_host(&env.cert_host, &env.username).await;

    let trust = TrustSnapshot::from_vault(vec![kh]);
    let target = ConnectTarget {
        host: env.cert_host.clone(),
        port: Port::SSH,
        username: env.username.clone(),
        auth: vec![AuthMethod::certificate(
            env.key_pem(),
            None,
            env.cert_openssh(),
        )],
        jump_chain: vec![],
    };

    let session = connect(&target, &trust, &SshConfig::default())
        .await
        .expect("cert auth succeeds");
    // This server only knows the quantum-safe key exchange of OpenSSH 9.0 to 9.8.
    let info = session.negotiated_info().expect("negotiated info present");
    assert!(info.kex.starts_with("sntrup761"), "{}", info.kex);
    let out = session.exec("id -un").await.expect("exec id -un");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "tester");
    session.disconnect().await.expect("clean disconnect");
}

#[tokio::test]
async fn rotated_host_key_hard_fails_with_mismatch() {
    let env = require_harness!();
    let old_kh = discover_known_host(&env.rotated_host, &env.username).await;
    let trust = TrustSnapshot::from_vault(vec![old_kh.clone()]);

    let target = ConnectTarget {
        host: env.rotated_host.clone(),
        port: Port::SSH,
        username: env.username.clone(),
        auth: vec![AuthMethod::private_key(env.key_pem(), None)],
        jump_chain: vec![],
    };

    // First connect with old key succeeds.
    let session = connect(&target, &trust, &SshConfig::default())
        .await
        .expect("initial connect to proj-rotated succeeds");
    session.disconnect().await.expect("disconnect");

    // Trigger host-key rotation on port 2222.
    let mut trig = TcpStream::connect((env.rotated_host.as_str(), 2222))
        .await
        .expect("connect rotation trigger port 2222");
    let mut resp = String::new();
    trig.read_to_string(&mut resp)
        .await
        .expect("read rotation confirmation");
    assert!(
        resp.contains("rotated"),
        "unexpected rotation response: {resp:?}"
    );

    // Reconnect with old trust snapshot MUST hard-fail with Mismatch. sshd starts again for its new
    // key: until then nobody answers, or the one that is about to end does.
    let until = Instant::now() + PATIENCE;
    let err = loop {
        match connect(&target, &trust, &SshConfig::default()).await {
            Err(err @ ConnectError::HostKeyRejected(_)) => break err,
            other if Instant::now() > until => panic!("not refused, but {other:?}"),
            _ => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    };
    match err {
        ConnectError::HostKeyRejected(rej) => match rej.decision {
            HostKeyDecision::Mismatch {
                known_fingerprints,
                presented_fingerprint,
                ..
            } => {
                assert_eq!(known_fingerprints.len(), 1);
                assert_ne!(known_fingerprints[0], presented_fingerprint);
            }
            other => panic!("expected Mismatch, got {other:?}"),
        },
        other => panic!("expected HostKeyRejected(Mismatch), got {other:?}"),
    }
}

#[tokio::test]
async fn revoked_host_key_is_rejected_even_when_also_trusted() {
    let env = require_harness!();
    let kh = discover_known_host(&env.key_host, &env.username).await;

    // Mark the key as trusted in vault, but revoked in user known_hosts.
    let revoked_line = format!("@revoked * {} {}\n", kh.algorithm, kh.public_key);
    let user_kh = KnownHostsFile::parse(&revoked_line);
    let trust = TrustSnapshot::new(vec![kh], user_kh);

    let target = ConnectTarget {
        host: env.key_host.clone(),
        port: Port::SSH,
        username: env.username.clone(),
        auth: vec![AuthMethod::private_key(env.key_pem(), None)],
        jump_chain: vec![],
    };

    let err = connect(&target, &trust, &SshConfig::default())
        .await
        .expect_err("revoked key must be rejected");
    match err {
        ConnectError::HostKeyRejected(rej) => {
            assert!(
                matches!(rej.decision, HostKeyDecision::Revoked { .. }),
                "expected Revoked, got {:?}",
                rej.decision
            );
        }
        other => panic!("expected HostKeyRejected(Revoked), got {other:?}"),
    }
}

#[tokio::test]
async fn two_hop_proxy_jump_verifies_both_hops_and_execs() {
    let env = require_harness!();
    let bastion_kh = discover_known_host(&env.bastion_host, &env.username).await;

    let key_auth = vec![AuthMethod::private_key(env.key_pem(), None)];
    let target = ConnectTarget {
        host: env.internal_host.clone(),
        port: Port::SSH,
        username: env.username.clone(),
        auth: key_auth.clone(),
        jump_chain: vec![JumpHop {
            host: env.bastion_host.clone(),
            port: Port::SSH,
            username: env.username.clone(),
            auth: key_auth,
        }],
    };

    // With only bastion trusted, internal hop must fail with Unknown for internal_host.
    let partial_trust = TrustSnapshot::from_vault(vec![bastion_kh.clone()]);
    let err = connect(&target, &partial_trust, &SshConfig::default())
        .await
        .expect_err("untrusted internal hop must fail");
    let internal_kh = match err {
        ConnectError::HostKeyRejected(rej) => {
            assert_eq!(rej.host, env.internal_host);
            assert!(matches!(rej.decision, HostKeyDecision::Unknown { .. }));
            rej.into_trusted_known_host(Timestamp::now())
                .unwrap()
                .unwrap()
        }
        other => panic!("expected HostKeyRejected(Unknown) for internal hop, got {other:?}"),
    };

    // The bastion answered, so the stop that failed is the server itself. A bastion that isn't
    // there is the first one.
    let stop = AtomicUsize::new(9);
    let config = SshConfig::default();
    let failed = connect_interactive_at(&target, &partial_trust, &config, &Nobody, &stop).await;
    assert!(failed.is_err());
    assert_eq!(stop.load(Ordering::Relaxed), 1);
    let mut gone = target.clone();
    gone.jump_chain[0].port = Port::new(1).unwrap();
    let failed = connect_interactive_at(&gone, &partial_trust, &config, &Nobody, &stop).await;
    assert!(!failed.unwrap_err().needs_user());
    assert_eq!(stop.load(Ordering::Relaxed), 0);

    // With both hops trusted, ProxyJump succeeds.
    let full_trust = TrustSnapshot::from_vault(vec![bastion_kh, internal_kh]);
    let session = connect(&target, &full_trust, &SshConfig::default())
        .await
        .expect("two-hop ProxyJump succeeds");
    assert!(
        session
            .negotiated_info()
            .expect("negotiated info")
            .strict_kex,
        "inner hop must also negotiate strict-kex"
    );

    let out = session.exec("id -un").await.expect("exec on internal host");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "tester");
    session.disconnect().await.expect("clean disconnect");
}

#[tokio::test]
async fn interactive_pty_shell_write_resize_and_exit() {
    let env = require_harness!();
    let kh = discover_known_host(&env.key_host, &env.username).await;

    let trust = TrustSnapshot::from_vault(vec![kh]);
    let target = ConnectTarget {
        host: env.key_host.clone(),
        port: Port::SSH,
        username: env.username.clone(),
        auth: vec![AuthMethod::private_key(env.key_pem(), None)],
        jump_chain: vec![],
    };

    let session = connect(&target, &trust, &SshConfig::default())
        .await
        .expect("connect for shell test");
    let mut shell = session
        .open_shell(PtyRequest {
            term: "xterm-256color".into(),
            cols: 80,
            rows: 24,
        })
        .await
        .expect("open PTY shell");

    shell.resize(120, 40).await.expect("resize PTY succeeds");
    shell
        .write(b"echo hi; exit 0\n")
        .await
        .expect("write command to shell");

    let mut collected = Vec::new();
    let mut exit_code = None;

    let read_res = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(ev) = shell.next_event().await {
            match ev {
                ShellEvent::Data(bytes) | ShellEvent::Stderr(bytes) => {
                    collected.extend_from_slice(&bytes);
                }
                ShellEvent::Exit(code) => {
                    exit_code = Some(code);
                }
                ShellEvent::Closed => break,
            }
        }
    })
    .await;
    assert!(read_res.is_ok(), "timed out waiting for shell exit");

    let output = String::from_utf8_lossy(&collected);
    assert!(
        output.contains("hi"),
        "expected 'hi' in shell output, got: {output:?}"
    );
    assert_eq!(exit_code, Some(0), "expected Exit(0) from shell");

    session.disconnect().await.expect("clean disconnect");
}

/// Types `command` into a fresh shell and returns the exit code and output once the shell closes.
async fn run_until_closed(env: &HarnessEnv, command: &str) -> (Option<u32>, String) {
    let kh = discover_known_host(&env.key_host, &env.username).await;
    let target = ConnectTarget {
        host: env.key_host.clone(),
        port: Port::SSH,
        username: env.username.clone(),
        auth: vec![AuthMethod::private_key(env.key_pem(), None)],
        jump_chain: vec![],
    };
    let session = connect(
        &target,
        &TrustSnapshot::from_vault(vec![kh]),
        &SshConfig::default(),
    )
    .await
    .expect("connect");
    let mut shell = session
        .open_shell(PtyRequest {
            term: "xterm-256color".into(),
            cols: 80,
            rows: 24,
        })
        .await
        .expect("open shell");
    shell.write(command.as_bytes()).await.expect("type command");
    let (mut code, mut output) = (None, Vec::new());
    tokio::time::timeout(Duration::from_secs(8), async {
        while let Some(ev) = shell.next_event().await {
            match ev {
                ShellEvent::Data(b) | ShellEvent::Stderr(b) => output.extend_from_slice(&b),
                ShellEvent::Exit(c) => code = Some(c),
                ShellEvent::Closed => break,
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the shell ended but was never reported closed (exit {code:?})"));
    let _ = session.disconnect().await;
    (code, String::from_utf8_lossy(&output).into_owned())
}

/// The server keeps the channel open while a program started in the shell still runs.
#[tokio::test]
async fn a_shell_that_leaves_a_job_running_still_closes() {
    let env = require_harness!();
    let (code, _) = run_until_closed(&env, "(trap '' HUP; sleep 25) & sleep 0.3; exit 3\n").await;
    assert_eq!(code, Some(3));
}

#[tokio::test]
async fn a_killed_shell_closes_with_the_signal_as_its_exit_code() {
    let env = require_harness!();
    let (code, _) = run_until_closed(&env, "kill -9 $$\n").await;
    assert_eq!(code, Some(128 + 9));
}

/// Closing soon after the exit must not cut off output that is still on its way.
#[tokio::test]
async fn output_before_the_exit_arrives_whole() {
    let env = require_harness!();
    let (code, output) = run_until_closed(&env, "seq 1 200000; echo all-of-it; exit 0\n").await;
    assert_eq!(code, Some(0));
    assert!(output.contains("200000\r\nall-of-it"));
}

#[tokio::test]
async fn revoked_vault_entry_is_rejected() {
    let env = require_harness!();
    let mut kh = discover_known_host(&env.key_host, &env.username).await;
    kh.marker = KnownHostMarker::Revoked;

    let trust = TrustSnapshot::from_vault(vec![kh]);
    let target = ConnectTarget {
        host: env.key_host.clone(),
        port: Port::SSH,
        username: env.username.clone(),
        auth: vec![AuthMethod::private_key(env.key_pem(), None)],
        jump_chain: vec![],
    };

    let err = connect(&target, &trust, &SshConfig::default())
        .await
        .expect_err("revoked vault key must be rejected");
    assert!(matches!(
        err,
        ConnectError::HostKeyRejected(rej) if matches!(rej.decision, HostKeyDecision::Revoked { .. })
    ));
}

#[tokio::test]
async fn local_and_dynamic_socks5_tunnels_forward_to_internal_host() {
    let env = require_harness!();
    let bastion_kh = discover_known_host(&env.bastion_host, &env.username).await;
    let trust = TrustSnapshot::from_vault(vec![bastion_kh]);

    let target = ConnectTarget {
        host: env.bastion_host.clone(),
        port: Port::SSH,
        username: env.username.clone(),
        auth: vec![AuthMethod::private_key(env.key_pem(), None)],
        jump_chain: vec![],
    };
    let session = std::sync::Arc::new(
        connect(&target, &trust, &SshConfig::default())
            .await
            .expect("connect to bastion"),
    );

    // 1. Local forward (-L) to proj-internal:22
    let local_tunnel = core_ssh::start_local_forward(
        std::sync::Arc::clone(&session),
        "127.0.0.1:0",
        env.internal_host.as_str().to_owned(),
        22,
    )
    .await
    .expect("start local forward");
    let local_addr = local_tunnel.bound_addr().expect("local bound addr");

    let mut stream = TcpStream::connect(local_addr)
        .await
        .expect("connect local forward");
    let mut banner = [0u8; 32];
    let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut banner))
        .await
        .expect("read banner timeout")
        .expect("read banner");
    let banner_str = String::from_utf8_lossy(&banner[..n]);
    assert!(
        banner_str.starts_with("SSH-2.0-"),
        "expected SSH banner over local forward, got {banner_str:?}"
    );
    drop(stream);
    local_tunnel.stop();

    // 2. Dynamic SOCKS5 forward (-D) to proj-internal:22
    let socks_tunnel =
        core_ssh::start_dynamic_socks5(std::sync::Arc::clone(&session), "127.0.0.1:0")
            .await
            .expect("start socks5 forward");
    let socks_addr = socks_tunnel.bound_addr().expect("socks bound addr");

    let mut s = TcpStream::connect(socks_addr)
        .await
        .expect("connect socks5");
    use tokio::io::AsyncWriteExt;
    s.write_all(&[0x05, 0x01, 0x00]).await.expect("greeting");
    let mut resp = [0u8; 2];
    s.read_exact(&mut resp).await.expect("greeting resp");
    assert_eq!(resp, [0x05, 0x00]);

    let host_bytes = env.internal_host.as_str().as_bytes();
    let mut req = Vec::with_capacity(7 + host_bytes.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host_bytes.len() as u8]);
    req.extend_from_slice(host_bytes);
    req.extend_from_slice(&22u16.to_be_bytes());
    s.write_all(&req).await.expect("connect req");
    let mut reply = [0u8; 10];
    s.read_exact(&mut reply).await.expect("connect reply");
    assert_eq!(reply[1], 0x00, "SOCKS5 CONNECT must succeed");

    let mut socks_banner = [0u8; 32];
    let n = tokio::time::timeout(Duration::from_secs(5), s.read(&mut socks_banner))
        .await
        .expect("read banner timeout")
        .expect("read banner");
    assert!(
        String::from_utf8_lossy(&socks_banner[..n]).starts_with("SSH-2.0-"),
        "expected SSH banner over SOCKS5"
    );
    drop(s);
    socks_tunnel.stop();
}

#[cfg(unix)]
#[tokio::test]
async fn builtin_ssh_agent_server_authenticates_against_harness() {
    let env = require_harness!();
    let kh = discover_known_host(&env.key_host, &env.username).await;
    let trust = TrustSnapshot::from_vault(vec![kh]);

    let ring = core_ssh::AgentKeyRing::new();
    ring.add_pem_key("harness-key", &env.key_pem(), None)
        .expect("load key into built-in agent");

    let sock_dir = std::env::temp_dir().join(format!("acorn-agent-test-{}", std::process::id()));
    let sock_path = sock_dir.join("agent.sock");
    let agent =
        core_ssh::SshAgentServer::bind(sock_path.clone(), ring, None).expect("bind built-in agent");

    let target = ConnectTarget {
        host: env.key_host.clone(),
        port: Port::SSH,
        username: env.username.clone(),
        auth: vec![AuthMethod::agent()],
        jump_chain: vec![],
    };
    let cfg = SshConfig {
        agent_socket: Some(sock_path.clone()),
        ..SshConfig::default()
    };

    let session = connect(&target, &trust, &cfg)
        .await
        .expect("auth via built-in SshAgentServer must succeed");
    let out = session.exec("id -un").await.expect("exec id -un");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "tester");
    session.disconnect().await.expect("disconnect");
    drop(agent);
    let _ = std::fs::remove_dir_all(&sock_dir);
}

/// Out through the server's port and back in here: `-R` against real OpenSSH.
#[tokio::test]
async fn a_remote_tunnel_carries_data_both_ways() {
    use tokio::io::AsyncWriteExt;
    let env = require_harness!();
    let known = discover_known_host(&env.bastion_host, &env.username).await;
    let target = ConnectTarget {
        host: env.bastion_host.clone(),
        port: Port::SSH,
        username: env.username.clone(),
        auth: vec![AuthMethod::private_key(env.key_pem(), None)],
        jump_chain: vec![],
    };
    let trust = TrustSnapshot::from_vault(vec![known]);
    let session = std::sync::Arc::new(
        connect(&target, &trust, &SshConfig::default())
            .await
            .expect("connect to bastion"),
    );
    let here = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = here.local_addr().unwrap().port();
    let tunnel = core_ssh::start_remote_forward(
        std::sync::Arc::clone(&session),
        "127.0.0.1",
        0, // the server picks a free one
        "127.0.0.1".into(),
        port,
    )
    .await
    .expect("start remote forward");
    let on_server = tunnel.remote_bound_port().unwrap();
    assert_ne!(on_server, 0);

    let mut visitor = session
        .open_direct_tcpip("127.0.0.1", on_server, "127.0.0.1", 1)
        .await
        .expect("reach the port on the server");
    let talk = async {
        visitor.write_all(b"ping").await.unwrap();
        let (mut served, _) = here.accept().await.unwrap();
        let mut got = [0u8; 4];
        served.read_exact(&mut got).await.unwrap();
        assert_eq!(&got, b"ping");
        served.write_all(b"pong").await.unwrap();
        visitor.read_exact(&mut got).await.unwrap();
        assert_eq!(&got, b"pong");
    };
    tokio::time::timeout(Duration::from_secs(10), talk)
        .await
        .expect("data flows through the remote tunnel");
    tunnel.stop();
}
