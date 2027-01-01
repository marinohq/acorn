//! Harness integration tests for interactive authentication: password prompts,
//! keyboard-interactive 2FA (PAM password + TOTP), partial success and cancelling.
//!
//! Skips when `HARNESS_*` is unset, unless `HARNESS_REQUIRED=1`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use core_domain::{Hostname, KnownHost, Port, Timestamp, Username};
use core_ssh::{
    AuthMethod, AuthPromptKind, AuthPromptRequest, AuthPrompter, ConnectError, ConnectTarget,
    JumpHop, PromptFuture, SshConfig, TrustSnapshot, connect, connect_interactive,
};
use hmac::{Hmac, KeyInit, Mac};
use secrecy::SecretString;
use sha1::Sha1;

fn env(name: &str) -> Option<String> {
    let v = std::env::var(name).ok();
    assert!(
        v.is_some() || std::env::var("HARNESS_REQUIRED").ok().as_deref() != Some("1"),
        "HARNESS_REQUIRED=1 is set, but {name} is missing"
    );
    v
}

macro_rules! harness {
    ($name:literal) => {
        match env($name) {
            Some(v) => v,
            None => {
                eprintln!("SKIPPED: {} not set", $name);
                return;
            }
        }
    };
}

fn password() -> String {
    std::env::var("HARNESS_PASSWORD").unwrap_or_else(|_| "harness-password".into())
}

fn key_pem() -> SecretString {
    let path = std::env::var("HARNESS_KEY").unwrap_or_else(|_| "/harness/id_ed25519".into());
    SecretString::from(std::fs::read_to_string(path).expect("read HARNESS_KEY"))
}

/// RFC 6238 code for the harness secret, right now.
fn totp() -> String {
    let secret = std::env::var("HARNESS_TOTP_SECRET").unwrap_or_else(|_| "JBSWY3DPEHPK3PXP".into());
    let (mut acc, mut bits, mut key) = (0u32, 0u32, Vec::new());
    for c in secret.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'2'..=b'7' => c - b'2' + 26,
            _ => panic!("bad base32"),
        };
        acc = (acc << 5) | u32::from(v);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            key.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    let step = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        / 30;
    let mut mac = Hmac::<Sha1>::new_from_slice(&key).unwrap();
    mac.update(&step.to_be_bytes());
    let h = mac.finalize().into_bytes();
    let o = usize::from(h[19] & 0xf);
    let n = u32::from_be_bytes([h[o] & 0x7f, h[o + 1], h[o + 2], h[o + 3]]);
    format!("{:06}", n % 1_000_000)
}

type AnswerFn = Box<dyn Fn(&AuthPromptRequest) -> Option<Vec<String>> + Send + Sync>;

/// Answers prompts from a closure and records what was asked.
struct Scripted {
    answer: AnswerFn,
    seen: Mutex<Vec<AuthPromptRequest>>,
}

impl Scripted {
    fn new(
        answer: impl Fn(&AuthPromptRequest) -> Option<Vec<String>> + Send + Sync + 'static,
    ) -> Self {
        Self {
            answer: Box::new(answer),
            seen: Mutex::new(Vec::new()),
        }
    }
    fn seen(&self) -> Vec<AuthPromptRequest> {
        self.seen.lock().unwrap().clone()
    }
}

impl AuthPrompter for Scripted {
    fn prompt(&self, request: AuthPromptRequest) -> PromptFuture<'_> {
        let answer = (self.answer)(&request);
        self.seen.lock().unwrap().push(request);
        Box::pin(async move { answer.map(|a| a.into_iter().map(SecretString::from).collect()) })
    }
}

/// Password and TOTP, whichever the server asks for.
fn pam_user() -> Scripted {
    Scripted::new(|r| {
        Some(
            r.fields
                .iter()
                .map(|f| {
                    if f.label.to_lowercase().contains("password") {
                        password()
                    } else {
                        totp()
                    }
                })
                .collect(),
        )
    })
}

fn target(host: &str, user: &str, auth: Vec<AuthMethod>) -> ConnectTarget {
    ConnectTarget {
        host: Hostname::new(host).unwrap(),
        port: Port::SSH,
        username: Username::new(user).unwrap(),
        auth,
        jump_chain: vec![],
    }
}

async fn known(host: &str) -> KnownHost {
    let err = connect(
        &target(host, "tester", vec![]),
        &TrustSnapshot::empty(),
        &SshConfig::default(),
    )
    .await
    .expect_err("first-seen host is rejected");
    match err {
        ConnectError::HostKeyRejected(r) => r
            .into_trusted_known_host(Timestamp::now())
            .unwrap()
            .unwrap(),
        other => panic!("expected HostKeyRejected, got {other:?}"),
    }
}

async fn trust(host: &str) -> TrustSnapshot {
    TrustSnapshot::from_vault(vec![known(host).await])
}

/// No agent: keeps these tests independent of the machine they run on.
fn config() -> SshConfig {
    SshConfig {
        agent_socket: Some("/nonexistent/agent.sock".into()),
        ..SshConfig::default()
    }
}

#[tokio::test]
async fn prompts_for_a_password_when_the_agent_has_nothing() {
    let host = harness!("HARNESS_PW_HOST");
    let user = Scripted::new(|_| Some(vec![password()]));
    let s = connect_interactive(
        &target(&host, "tester", vec![AuthMethod::agent()]),
        &trust(&host).await,
        &config(),
        &user,
    )
    .await
    .expect("prompted password signs in");
    assert_eq!(s.exec("id -un").await.unwrap().stdout, b"tester\n");

    let seen = user.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].kind, AuthPromptKind::Password);
    assert_eq!(seen[0].host.as_str(), host);
    assert_eq!(seen[0].username.as_str(), "tester");
    assert_eq!(seen[0].attempt, 1);
    assert!(!seen[0].fields[0].echo);
}

#[tokio::test]
async fn a_wrong_password_asks_again_and_then_works() {
    let host = harness!("HARNESS_PW_HOST");
    let user = Scripted::new(|r| {
        Some(vec![if r.attempt == 1 {
            "typo".into()
        } else {
            password()
        }])
    });
    connect_interactive(
        &target(&host, "tester", vec![]),
        &trust(&host).await,
        &config(),
        &user,
    )
    .await
    .expect("second attempt signs in");
    let attempts: Vec<u32> = user.seen().iter().map(|r| r.attempt).collect();
    assert_eq!(attempts, [1, 2]);
}

#[tokio::test]
async fn gives_up_after_three_wrong_passwords_without_leaking_them() {
    let host = harness!("HARNESS_PW_HOST");
    let user = Scripted::new(|_| Some(vec!["wrong-secret-pw-4242".into()]));
    let err = connect_interactive(
        &target(&host, "tester", vec![]),
        &trust(&host).await,
        &config(),
        &user,
    )
    .await
    .expect_err("wrong passwords fail");
    assert_eq!(user.seen().len(), 3);
    assert!(matches!(err, ConnectError::AuthFailed { .. }), "{err:?}");
    assert!(!format!("{err} {err:?}").contains("4242"));
}

#[tokio::test]
async fn cancelling_the_prompt_is_not_an_auth_failure() {
    let host = harness!("HARNESS_PW_HOST");
    let user = Scripted::new(|_| None);
    let err = connect_interactive(
        &target(&host, "tester", vec![]),
        &trust(&host).await,
        &config(),
        &user,
    )
    .await
    .expect_err("cancelled");
    assert!(matches!(err, ConnectError::AuthCancelled), "{err:?}");
    assert_eq!(user.seen().len(), 1);
}

#[tokio::test]
async fn keyboard_interactive_asks_for_password_then_totp() {
    let host = harness!("HARNESS_OTP_HOST");
    let user = pam_user();
    let s = connect_interactive(
        &target(&host, "tester", vec![]),
        &trust(&host).await,
        &config(),
        &user,
    )
    .await
    .expect("password + TOTP signs in");
    assert_eq!(s.exec("id -un").await.unwrap().stdout, b"tester\n");
    let labels: Vec<String> = user
        .seen()
        .iter()
        .flat_map(|r| r.fields.iter().map(|f| f.label.to_lowercase()))
        .collect();
    assert_eq!(labels.len(), 2, "{labels:?}");
    assert!(labels[0].contains("password"));
    assert!(labels[1].contains("code"));
}

#[tokio::test]
async fn a_stored_password_answers_the_password_step_so_only_the_code_is_asked() {
    let host = harness!("HARNESS_OTP_HOST");
    let user = pam_user();
    let auth = vec![AuthMethod::password(SecretString::from(password()))];
    connect_interactive(
        &target(&host, "tester", auth),
        &trust(&host).await,
        &config(),
        &user,
    )
    .await
    .expect("stored password + typed TOTP signs in");
    let seen = user.seen();
    assert_eq!(seen.len(), 1, "only the code is asked: {seen:?}");
    assert!(seen[0].fields[0].label.to_lowercase().contains("code"));
}

#[tokio::test]
async fn key_then_second_factor_continues_after_partial_success() {
    let host = harness!("HARNESS_OTP_HOST");
    let user = pam_user();
    let auth = vec![AuthMethod::private_key(key_pem(), None)];
    let s = connect_interactive(
        &target(&host, "twofactor", auth),
        &trust(&host).await,
        &config(),
        &user,
    )
    .await
    .expect("publickey + keyboard-interactive signs in");
    assert_eq!(s.exec("id -un").await.unwrap().stdout, b"twofactor\n");
}

#[tokio::test]
async fn a_jump_host_prompt_names_the_jump_host_not_the_target() {
    let jump = harness!("HARNESS_PW_HOST");
    let dest = harness!("HARNESS_KEY_HOST");
    let trust = TrustSnapshot::from_vault(vec![known(&jump).await, known(&dest).await]);
    let mut t = target(
        &dest,
        "tester",
        vec![AuthMethod::private_key(key_pem(), None)],
    );
    t.jump_chain.push(JumpHop {
        host: Hostname::new(&jump).unwrap(),
        port: Port::SSH,
        username: Username::new("tester").unwrap(),
        auth: vec![],
    });
    let user = Scripted::new(|_| Some(vec![password()]));
    connect_interactive(&t, &trust, &config(), &user)
        .await
        .expect("password on the jump host, key on the target");
    let seen = user.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].host.as_str(), jump);
    assert_eq!(seen[0].hop, Some(0));
}

/// Servers drop the connection after MaxAuthTries (6). An agent full of keys used
/// to burn through that before the user could type a password.
#[cfg(unix)]
#[tokio::test]
async fn an_agent_full_of_wrong_keys_still_reaches_the_password_prompt() {
    let host = harness!("HARNESS_OTP_HOST");
    let ring = core_ssh::AgentKeyRing::new();
    let dir = std::env::temp_dir().join(format!("acorn-many-keys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..8 {
        let path = dir.join(format!("k{i}"));
        let ok = std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(ok.success());
        let pem = SecretString::from(std::fs::read_to_string(&path).unwrap());
        ring.add_pem_key(format!("k{i}"), &pem, None).unwrap();
    }
    let sock = dir.join("sock").join("agent.sock");
    let agent = core_ssh::SshAgentServer::bind(sock.clone(), ring, None).unwrap();
    let cfg = SshConfig {
        agent_socket: Some(sock),
        ..SshConfig::default()
    };
    // `twofactor` accepts publickey, so every wrong key counts as a failure.
    let user = pam_user();
    let auth = vec![
        AuthMethod::agent(),
        AuthMethod::private_key(key_pem(), None),
    ];
    let res = connect_interactive(
        &target(&host, "twofactor", auth),
        &trust(&host).await,
        &cfg,
        &user,
    )
    .await;
    drop(agent);
    let _ = std::fs::remove_dir_all(&dir);
    res.expect("reconnects without the agent and signs in");
}

#[test]
fn passphrase_protected_keys_are_told_apart_from_garbage() {
    let dir = std::env::temp_dir().join(format!("acorn-keycheck-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let check = |name: &str, pass: &str, given: Option<&str>| {
        let path = dir.join(name);
        let ok = std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", pass, "-f"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(ok.success());
        let pem = SecretString::from(std::fs::read_to_string(path).unwrap());
        core_ssh::check_private_key(&pem, given.map(SecretString::from).as_ref())
    };
    let plain = check("plain", "", None);
    let locked = check("locked", "a passphrase", None);
    let opened = check("opened", "a passphrase", Some("a passphrase"));
    let wrong = check("wrong", "a passphrase", Some("another one"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(plain, Ok(()));
    assert_eq!(locked, Err(core_ssh::KeyProblem::NeedsPassphrase));
    assert_eq!(opened, Ok(()));
    assert_eq!(wrong, Err(core_ssh::KeyProblem::WrongPassphrase));
    assert_eq!(
        core_ssh::check_private_key(&SecretString::from("nope"), None),
        Err(core_ssh::KeyProblem::Unreadable)
    );
}

#[tokio::test]
async fn an_installed_key_signs_in_and_is_added_only_once() {
    let host = harness!("HARNESS_PW_HOST");
    let session = connect(
        &target(
            &host,
            "tester",
            vec![AuthMethod::password(SecretString::from(password()))],
        ),
        &trust(&host).await,
        &config(),
    )
    .await
    .unwrap();
    // The last line has no newline, and the comment tries to break out of the quoting.
    session
        .exec("mkdir -p ~/.ssh; cp ~/.ssh/authorized_keys /tmp/ak.bak 2>/dev/null; printf '# mine' > ~/.ssh/authorized_keys")
        .await
        .unwrap();
    let key = core_ssh::generate_ed25519("ada's '$(touch /tmp/pwned)' key").unwrap();
    let first = core_ssh::install_public_key(&session, &key.public_key).await;
    let second = core_ssh::install_public_key(&session, &key.public_key).await;
    let check = session
        .exec("cat ~/.ssh/authorized_keys; ls /tmp/pwned 2>/dev/null")
        .await
        .unwrap();
    session
        .exec("rm -f ~/.ssh/authorized_keys; mv /tmp/ak.bak ~/.ssh/authorized_keys 2>/dev/null")
        .await
        .unwrap();

    assert!(first.unwrap().added);
    assert!(!second.unwrap().added);
    assert_eq!(
        String::from_utf8(check.stdout).unwrap(),
        format!("# mine\n{}\n", key.public_key)
    );
}

/// A server that can only sign with SHA-1 is refused before a password could be sent, and
/// before the user is asked to trust its key.
#[tokio::test]
async fn a_server_with_only_sha1_signatures_is_refused() {
    let host = harness!("HARNESS_LEGACY_HOST");
    let err = connect(
        &target(&host, "tester", vec![]),
        &TrustSnapshot::empty(),
        &config(),
    )
    .await
    .expect_err("must not connect");
    assert!(
        !matches!(
            err,
            ConnectError::HostKeyRejected(_) | ConnectError::AuthCancelled
        ),
        "refused for the wrong reason: {err}"
    );
    let text = err.to_string().to_lowercase();
    assert!(text.contains("algorithm"), "should say why: {text}");
}

/// Sign in with the password, install a new key, and hand over what a proof needs.
async fn with_new_key(
    host: &str,
    user: &str,
) -> (
    core_ssh::Session,
    core_ssh::GeneratedKey,
    core_ssh::Installed,
    TrustSnapshot,
) {
    let trust = trust(host).await;
    let auth = vec![AuthMethod::password(SecretString::from(password()))];
    let session = connect(&target(host, user, auth), &trust, &config())
        .await
        .unwrap();
    let key = core_ssh::generate_ed25519("proof").unwrap();
    let installed = core_ssh::install_public_key(&session, &key.public_key)
        .await
        .unwrap();
    (session, key, installed, trust)
}

/// Would answer with the right password, which must never count as a proof.
fn knows_the_password() -> Scripted {
    Scripted::new(|_| Some(vec![password()]))
}

async fn prove(
    host: &str,
    user: &str,
    session: &core_ssh::Session,
    key: &core_ssh::GeneratedKey,
    trust: &TrustSnapshot,
) -> Result<(), core_ssh::ProofError> {
    let user_asked = knows_the_password();
    let result = core_ssh::prove_key(
        &target(host, user, vec![]),
        &key.private_key,
        &session.negotiated_info().unwrap(),
        trust,
        &config(),
        &user_asked,
    )
    .await;
    assert!(user_asked.seen().is_empty(), "nobody is asked");
    result
}

#[tokio::test]
async fn a_new_key_is_proven_over_a_second_connection() {
    let host = harness!("HARNESS_BOTH_HOST");
    // Also where the login shell is csh, which reads no POSIX script.
    for user in ["tester", "cshell"] {
        let (session, key, installed, trust) = with_new_key(&host, user).await;
        assert!(installed.added);
        assert!(!installed.writable_by_others);
        prove(&host, user, &session, &key, &trust).await.unwrap();

        // Another key proves nothing, though the password would open the server.
        let other = core_ssh::generate_ed25519("other").unwrap();
        let refused = prove(&host, user, &session, &other, &trust).await;
        assert!(
            matches!(refused, Err(core_ssh::ProofError::Refused)),
            "{refused:?}"
        );
    }
}

#[tokio::test]
async fn a_home_folder_that_others_may_write_to_is_named_as_the_reason() {
    let host = harness!("HARNESS_BOTH_HOST");
    let (session, key, installed, trust) = with_new_key(&host, "opendoor").await;
    assert!(installed.writable_by_others);
    let refused = prove(&host, "opendoor", &session, &key, &trust).await;
    assert!(
        matches!(refused, Err(core_ssh::ProofError::Refused)),
        "{refused:?}"
    );
}

#[tokio::test]
async fn a_server_that_takes_only_passwords_keeps_its_password() {
    let host = harness!("HARNESS_PW_HOST");
    let trust = trust(&host).await;
    let auth = vec![AuthMethod::password(SecretString::from(password()))];
    let session = connect(&target(&host, "tester", auth), &trust, &config())
        .await
        .unwrap();
    let key = core_ssh::generate_ed25519("unused").unwrap();
    let refused = prove(&host, "tester", &session, &key, &trust).await;
    assert!(
        matches!(refused, Err(core_ssh::ProofError::Refused)),
        "{refused:?}"
    );
}

#[tokio::test]
async fn a_key_that_needs_a_code_too_is_no_proof() {
    let host = harness!("HARNESS_OTP_HOST");
    let trust = trust(&host).await;
    let auth = vec![AuthMethod::private_key(key_pem(), None)];
    let session = connect_interactive(
        &target(&host, "twofactor", auth),
        &trust,
        &config(),
        &pam_user(),
    )
    .await
    .unwrap();
    let key = core_ssh::GeneratedKey {
        private_key: key_pem(),
        public_key: String::new(),
    };
    let refused = prove(&host, "twofactor", &session, &key, &trust).await;
    assert!(
        matches!(refused, Err(core_ssh::ProofError::Refused)),
        "{refused:?}"
    );
}

/// The server has one key in use, one for later, and one of another type.
#[tokio::test]
async fn keys_that_a_server_announces_are_proven_before_they_are_offered() {
    let host = harness!("HARNESS_BOTH_HOST");
    let trust = trust(&host).await;
    let auth = || vec![AuthMethod::password(SecretString::from(password()))];
    let to = target(&host, "tester", auth());
    let session = connect(&to, &trust, &config()).await.unwrap();
    let said = session.announced_keys(&to.host, to.port, &trust).await;
    let Some(core_ssh::Announcement::Update(update)) = said else {
        panic!("{said:?}");
    };
    let mut types: Vec<_> = update
        .new_keys()
        .iter()
        .map(|k| k.algorithm.as_str())
        .collect();
    types.sort_unstable();
    assert_eq!(types, ["ecdsa-sha2-nistp256", "ssh-ed25519"]);
    assert!(update.gone_keys().is_empty());
    assert!(update.worth_asking(&trust));
    assert!(update.still_holds(&trust));
    // The connection goes on.
    assert_eq!(session.exec("echo on").await.unwrap().stdout, b"on\n");

    // With all of them saved, and one more that the server never had, only that one is left over.
    let mut keys = trust.vault_known_hosts.clone();
    keys.extend(update.new_keys().iter().cloned());
    let other = core_ssh::generate_ed25519("old").unwrap().public_key;
    let mut old = keys[0].clone();
    old.public_key = other.split(' ').nth(1).unwrap().to_owned();
    keys.push(old.clone());
    let trust = TrustSnapshot::from_vault(keys);
    let session = connect(&to, &trust, &config()).await.unwrap();
    let said = session.announced_keys(&to.host, to.port, &trust).await;
    let Some(core_ssh::Announcement::Update(update)) = said else {
        panic!("{said:?}");
    };
    assert!(update.new_keys().is_empty());
    assert_eq!(update.gone_keys(), [old]);
    assert!(update.worth_asking(&trust));
}

#[tokio::test]
async fn a_server_known_by_its_certificate_announces_nothing_to_the_user() {
    let host = harness!("HARNESS_BOTH_HOST");
    let trust = trust(&host).await;
    let mut ca = trust.vault_known_hosts[0].clone();
    ca.marker = core_domain::KnownHostMarker::CertAuthority;
    let with_ca = TrustSnapshot::from_vault(vec![trust.vault_known_hosts[0].clone(), ca]);
    let auth = vec![AuthMethod::password(SecretString::from(password()))];
    let to = target(&host, "tester", auth);
    let session = connect(&to, &with_ca, &config()).await.unwrap();
    assert_eq!(
        session.announced_keys(&to.host, to.port, &with_ca).await,
        None
    );
}
