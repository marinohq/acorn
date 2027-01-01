//! Hardware security keys (FIDO, such as a YubiKey) through the SSH agent, against a real OpenSSH server.
//! The agent in this file does what the hardware does: it signs the application, a flag for the
//! touch, a counter and the hash of the data, as OpenSSH's PROTOCOL.u2f says.
//!
//! Skips when `HARNESS_*` is unset, unless `HARNESS_REQUIRED=1`.

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use base64::Engine as _;
use core_domain::{Hostname, KnownHost, Port, Timestamp, Username};
use core_ssh::{
    AuthMethod, ConnectError, ConnectTarget, KeyProblem, SshConfig, TrustSnapshot,
    check_private_key, connect,
};
use russh::keys::signature::Signer as _;
use russh::keys::ssh_key::{Algorithm, EcdsaCurve};
use russh::keys::{PrivateKey, PublicKeyBase64 as _};
use secrecy::SecretString;
use sha2::{Digest as _, Sha256};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{UnixListener, UnixStream};

const APPLICATION: &[u8] = b"ssh:";
const TOUCHED: u8 = 1;

fn string(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend(u32::try_from(bytes.len()).unwrap().to_be_bytes());
    out.extend(bytes);
}

fn take<'a>(from: &mut &'a [u8]) -> &'a [u8] {
    let (len, rest) = from.split_at(4);
    let (bytes, rest) = rest.split_at(u32::from_be_bytes(len.try_into().unwrap()) as usize);
    *from = rest;
    bytes
}

/// A security key made of software.
struct SecurityKey {
    kind: &'static str,
    inner: PrivateKey,
    flags: u8,
}

impl SecurityKey {
    fn new(kind: &'static str, inner: Algorithm, flags: u8) -> Self {
        let inner = PrivateKey::random(&mut rand::rng(), inner).unwrap();
        Self { kind, inner, flags }
    }

    /// The public key: that of the key inside, with another name and the application.
    fn public(&self) -> Vec<u8> {
        let plain = self.inner.public_key().public_key_bytes();
        let mut rest = &plain[..];
        take(&mut rest);
        let mut out = Vec::new();
        string(&mut out, self.kind.as_bytes());
        out.extend(rest);
        string(&mut out, APPLICATION);
        out
    }

    fn sign(&self, data: &[u8]) -> Vec<u8> {
        let counter = 7u32.to_be_bytes();
        let mut signed = Sha256::digest(APPLICATION).to_vec();
        signed.push(self.flags);
        signed.extend(counter);
        signed.extend(Sha256::digest(data));
        let signature = self.inner.key_data().try_sign(&signed).unwrap();
        let mut out = Vec::new();
        string(&mut out, self.kind.as_bytes());
        string(&mut out, signature.as_bytes());
        out.push(self.flags);
        out.extend(counter);
        out
    }

    async fn answer(&self, stream: &mut UnixStream) -> std::io::Result<()> {
        loop {
            let len = stream.read_u32().await?;
            let mut ask = vec![0; len as usize];
            stream.read_exact(&mut ask).await?;
            let mut say = Vec::new();
            match ask[0] {
                11 => {
                    say.push(12);
                    say.extend(1u32.to_be_bytes());
                    string(&mut say, &self.public());
                    string(&mut say, b"security key");
                }
                13 => {
                    let mut rest = &ask[1..];
                    assert_eq!(take(&mut rest), self.public());
                    say.push(14);
                    string(&mut say, &self.sign(take(&mut rest)));
                }
                _ => say.push(5),
            }
            stream.write_u32(u32::try_from(say.len()).unwrap()).await?;
            stream.write_all(&say).await?;
        }
    }
}

fn target(host: &str, auth: Vec<AuthMethod>) -> ConnectTarget {
    ConnectTarget {
        host: Hostname::new(host).unwrap(),
        port: Port::SSH,
        username: Username::new("tester").unwrap(),
        auth,
        jump_chain: vec![],
    }
}

async fn known(host: &str) -> KnownHost {
    let first = connect(
        &target(host, vec![]),
        &TrustSnapshot::empty(),
        &SshConfig::default(),
    )
    .await;
    match first {
        Err(ConnectError::HostKeyRejected(r)) => r
            .into_trusted_known_host(Timestamp::now())
            .unwrap()
            .unwrap(),
        Err(other) => panic!("expected HostKeyRejected, got {other:?}"),
        Ok(_) => panic!("an unknown server was accepted"),
    }
}

/// Whether a server that knows the key lets it in.
async fn signs_in(key: SecurityKey) -> Option<bool> {
    let Ok(host) = std::env::var("HARNESS_KEY_HOST") else {
        assert!(std::env::var("HARNESS_REQUIRED").ok().as_deref() != Some("1"));
        eprintln!("SKIPPED: HARNESS_KEY_HOST not set");
        return None;
    };
    let pem = std::env::var("HARNESS_KEY").unwrap_or_else(|_| "/harness/id_ed25519".into());
    let pem = SecretString::from(std::fs::read_to_string(pem).unwrap());
    let trust = TrustSnapshot::from_vault(vec![known(&host).await]);

    let line = base64::engine::general_purpose::STANDARD.encode(key.public());
    let mark = format!("{}-{}", key.kind.len(), key.flags);
    let admin = connect(
        &target(&host, vec![AuthMethod::private_key(pem, None)]),
        &trust,
        &SshConfig::default(),
    )
    .await
    .unwrap();
    // The home folder is shared by all tests of this server: add a line, and take only it away.
    let add = format!(
        "echo '{} {line} {mark}' >> ~/.ssh/authorized_keys",
        key.kind
    );
    assert_eq!(admin.exec(&add).await.unwrap().exit_status, Some(0));

    let socket: PathBuf =
        std::env::temp_dir().join(format!("acorn-sk-{}-{mark}", std::process::id()));
    let listener = UnixListener::bind(&socket).unwrap();
    let agent = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let _ = key.answer(&mut stream).await;
        }
    });
    let config = SshConfig {
        agent_socket: Some(socket.clone()),
        ..SshConfig::default()
    };
    let signed_in = connect(&target(&host, vec![AuthMethod::agent()]), &trust, &config).await;
    agent.abort();
    std::fs::remove_file(&socket).unwrap();
    let remove = format!("sed -i '\\| {mark}$|d' ~/.ssh/authorized_keys");
    assert_eq!(admin.exec(&remove).await.unwrap().exit_status, Some(0));
    Some(signed_in.is_ok())
}

#[tokio::test]
async fn an_ed25519_security_key_signs_in() {
    let key = SecurityKey::new("sk-ssh-ed25519@openssh.com", Algorithm::Ed25519, TOUCHED);
    assert_ne!(signs_in(key).await, Some(false));
}

#[tokio::test]
async fn an_ecdsa_security_key_signs_in() {
    let curve = EcdsaCurve::NistP256;
    let key = SecurityKey::new(
        "sk-ecdsa-sha2-nistp256@openssh.com",
        Algorithm::Ecdsa { curve },
        TOUCHED,
    );
    assert_ne!(signs_in(key).await, Some(false));
}

/// The server sees what this test believes it sees: without the touch it says no.
#[tokio::test]
async fn a_security_key_nobody_touched_is_refused() {
    let key = SecurityKey::new("sk-ssh-ed25519@openssh.com", Algorithm::Ed25519, 0);
    assert_ne!(signs_in(key).await, Some(true));
}

/// What `ssh-keygen -t ed25519-sk` writes. The key itself never leaves the hardware.
#[test]
fn the_file_of_a_security_key_is_recognised() {
    let key = SecurityKey::new("sk-ssh-ed25519@openssh.com", Algorithm::Ed25519, TOUCHED);
    let public = key.public();
    let mut private = vec![1, 2, 3, 4, 1, 2, 3, 4];
    private.extend(&public);
    private.push(TOUCHED);
    string(&mut private, b"handle inside the hardware");
    string(&mut private, b"");
    string(&mut private, b"me");
    for pad in 1..=(8 - private.len() % 8) % 8 {
        private.push(u8::try_from(pad).unwrap());
    }
    let mut file = b"openssh-key-v1\0".to_vec();
    string(&mut file, b"none");
    string(&mut file, b"none");
    string(&mut file, b"");
    file.extend(1u32.to_be_bytes());
    string(&mut file, &public);
    string(&mut file, &private);
    let text = base64::engine::general_purpose::STANDARD.encode(file);
    let lines: Vec<&str> = text
        .as_bytes()
        .chunks(70)
        .map(|line| std::str::from_utf8(line).unwrap())
        .collect();
    let pem = format!(
        "-----BEGIN OPENSSH PRIVATE KEY-----\n{}\n-----END OPENSSH PRIVATE KEY-----\n",
        lines.join("\n")
    );
    assert_eq!(
        check_private_key(&SecretString::from(pem), None),
        Err(KeyProblem::SecurityKey)
    );
}
