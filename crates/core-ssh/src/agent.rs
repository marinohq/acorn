//! Optional built-in SSH agent (`draft-miller-ssh-agent`) over a local Unix socket.
//!
//! Serves vault SSH keys directly from memory without ever writing private keys to disk.
//! Socket directory is created with `0700` permissions and the socket file is set to `0600`.
//! Supports an optional confirmation callback before performing any signature.

use std::collections::BTreeMap;
#[cfg(unix)]
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use russh::keys::ssh_key::PublicKey;
use russh::keys::{HashAlg, PrivateKey, decode_secret_key};
use secrecy::{ExposeSecret, SecretString};
#[cfg(unix)]
use tokio::io::{AsyncReadExt, AsyncWriteExt};
#[cfg(unix)]
use tokio::sync::watch;
#[cfg(unix)]
use tokio::task::JoinSet;

use crate::SshError;

const SSH_AGENT_FAILURE: u8 = 5;
const SSH_AGENTC_REQUEST_IDENTITIES: u8 = 11;
const SSH_AGENT_IDENTITIES_ANSWER: u8 = 12;
const SSH_AGENTC_SIGN_REQUEST: u8 = 13;
const SSH_AGENT_SIGN_RESPONSE: u8 = 14;

const SSH_AGENT_RSA_SHA2_256: u32 = 0x02;
const SSH_AGENT_RSA_SHA2_512: u32 = 0x04;

/// Maximum incoming SSH agent message size (256 KiB).
#[cfg(unix)]
const MAX_AGENT_MSG_LEN: usize = 256 * 1024;

/// Confirmation callback invoked before signing with a vault key.
pub type SignConfirmFn = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;

struct LoadedKey {
    comment: String,
    key: PrivateKey,
    pub_blob: Vec<u8>,
}

/// In-memory key ring served by [`SshAgentServer`].
#[derive(Clone, Default)]
pub struct AgentKeyRing {
    keys: Arc<RwLock<BTreeMap<Vec<u8>, LoadedKey>>>,
}

impl AgentKeyRing {
    /// Create an empty key ring.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an OpenSSH private key (PEM) to the in-memory ring.
    ///
    /// # Errors
    /// Returns [`SshError::Protocol`] if the key cannot be decoded.
    pub fn add_pem_key(
        &self,
        comment: impl Into<String>,
        pem: &SecretString,
        passphrase: Option<&SecretString>,
    ) -> Result<String, SshError> {
        let key = decode_secret_key(
            pem.expose_secret(),
            passphrase.map(ExposeSecret::expose_secret),
        )
        .map_err(|e| SshError::Protocol {
            message: format!("failed to decode private key: {e}"),
        })?;
        let pub_key: PublicKey = key.public_key().clone();
        let pub_blob = pub_key.to_bytes().map_err(|e| SshError::Protocol {
            message: format!("failed to encode public key: {e}"),
        })?;
        let fp = pub_key.fingerprint(HashAlg::Sha256).to_string();
        if let Ok(mut guard) = self.keys.write() {
            guard.insert(
                pub_blob.clone(),
                LoadedKey {
                    comment: comment.into(),
                    key,
                    pub_blob,
                },
            );
        }
        Ok(fp)
    }

    /// Serve exactly the keys of `other` from now on, for whoever holds this ring.
    pub fn replace_with(&self, other: &Self) {
        let new = other
            .keys
            .write()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        if let Ok(mut guard) = self.keys.write() {
            *guard = new;
        }
    }

    /// Clear all keys (e.g. when the vault locks).
    pub fn clear(&self) {
        if let Ok(mut guard) = self.keys.write() {
            guard.clear();
        }
    }

    /// Number of currently loaded identities.
    #[must_use]
    pub fn len(&self) -> usize {
        self.keys.read().map(|g| g.len()).unwrap_or(0)
    }

    /// Whether the key ring has no keys.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Process a single raw SSH agent wire request and return the wire response body.
    #[must_use]
    pub fn handle_message(&self, msg: &[u8], confirm: Option<&SignConfirmFn>) -> Vec<u8> {
        let Some(&msg_type) = msg.first() else {
            return vec![SSH_AGENT_FAILURE];
        };
        match msg_type {
            SSH_AGENTC_REQUEST_IDENTITIES => self.handle_list(),
            SSH_AGENTC_SIGN_REQUEST => self.handle_sign(&msg[1..], confirm),
            _ => vec![SSH_AGENT_FAILURE],
        }
    }

    fn handle_list(&self) -> Vec<u8> {
        let Ok(guard) = self.keys.read() else {
            return vec![SSH_AGENT_FAILURE];
        };
        let mut out = Vec::new();
        out.push(SSH_AGENT_IDENTITIES_ANSWER);
        let count = u32::try_from(guard.len()).unwrap_or(u32::MAX);
        out.extend_from_slice(&count.to_be_bytes());
        for entry in guard.values() {
            write_ssh_bytes(&mut out, &entry.pub_blob);
            write_ssh_bytes(&mut out, entry.comment.as_bytes());
        }
        out
    }

    fn handle_sign(&self, mut payload: &[u8], confirm: Option<&SignConfirmFn>) -> Vec<u8> {
        let Some(key_blob) = read_ssh_bytes(&mut payload) else {
            return vec![SSH_AGENT_FAILURE];
        };
        let Some(data) = read_ssh_bytes(&mut payload) else {
            return vec![SSH_AGENT_FAILURE];
        };
        if payload.len() < 4 {
            return vec![SSH_AGENT_FAILURE];
        }
        let flags = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);

        let Ok(guard) = self.keys.read() else {
            return vec![SSH_AGENT_FAILURE];
        };
        let Some(entry) = guard.get(key_blob) else {
            return vec![SSH_AGENT_FAILURE];
        };

        if let Some(cb) = confirm {
            let fp = entry
                .key
                .public_key()
                .fingerprint(HashAlg::Sha256)
                .to_string();
            if !cb(&entry.comment, &fp) {
                return vec![SSH_AGENT_FAILURE];
            }
        }

        let hash_alg = if (flags & SSH_AGENT_RSA_SHA2_512) != 0 {
            Some(HashAlg::Sha512)
        } else if (flags & SSH_AGENT_RSA_SHA2_256) != 0 {
            Some(HashAlg::Sha256)
        } else {
            None
        };

        let sig: russh::keys::ssh_key::Signature = match entry.key.key_data() {
            russh::keys::ssh_key::private::KeypairData::Rsa(rsa) => {
                match russh::keys::signature::Signer::try_sign(&(rsa, hash_alg), data) {
                    Ok(s) => s,
                    Err(_) => return vec![SSH_AGENT_FAILURE],
                }
            }
            other => match russh::keys::signature::Signer::try_sign(other, data) {
                Ok(s) => s,
                Err(_) => return vec![SSH_AGENT_FAILURE],
            },
        };

        let mut sig_blob = Vec::new();
        write_ssh_bytes(&mut sig_blob, sig.algorithm().as_str().as_bytes());
        write_ssh_bytes(&mut sig_blob, sig.as_bytes());

        let mut out = Vec::with_capacity(1 + 4 + sig_blob.len());
        out.push(SSH_AGENT_SIGN_RESPONSE);
        write_ssh_bytes(&mut out, &sig_blob);
        out
    }
}

fn write_ssh_bytes(dst: &mut Vec<u8>, bytes: &[u8]) {
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    dst.extend_from_slice(&len.to_be_bytes());
    dst.extend_from_slice(bytes);
}

fn read_ssh_bytes<'a>(src: &mut &'a [u8]) -> Option<&'a [u8]> {
    if src.len() < 4 {
        return None;
    }
    let len = u32::from_be_bytes([src[0], src[1], src[2], src[3]]) as usize;
    *src = &src[4..];
    if src.len() < len {
        return None;
    }
    let (head, tail) = src.split_at(len);
    *src = tail;
    Some(head)
}

/// Running local Unix-socket SSH agent server.
#[cfg(unix)]
pub struct SshAgentServer {
    socket_path: PathBuf,
    file: Option<(u64, u64)>,
    ring: AgentKeyRing,
    shutdown_tx: watch::Sender<bool>,
    task: Option<tokio::task::JoinHandle<()>>,
}

#[cfg(unix)]
impl SshAgentServer {
    /// Start listening on `socket_path` (creating its parent dir with `0700` and setting
    /// the socket permissions to `0600`).
    ///
    /// # Errors
    /// Returns [`SshError::Channel`] if creating the directory or binding the socket fails.
    pub fn bind(
        socket_path: PathBuf,
        ring: AgentKeyRing,
        confirm: Option<SignConfirmFn>,
    ) -> Result<Self, SshError> {
        use std::os::unix::fs::PermissionsExt;

        // A folder that was there already may be anybody's, /tmp for one, and keeps its rights.
        if let Some(parent) = socket_path.parent().filter(|p| !p.exists()) {
            std::fs::create_dir_all(parent).map_err(|e| SshError::Channel {
                message: format!("failed to create agent dir: {e}"),
            })?;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
        if std::os::unix::net::UnixStream::connect(&socket_path).is_ok() {
            return Err(SshError::Channel {
                message: format!("another agent already runs at {}", socket_path.display()),
            });
        }
        let _ = std::fs::remove_file(&socket_path);

        let listener =
            tokio::net::UnixListener::bind(&socket_path).map_err(|e| SshError::Channel {
                message: format!("failed to bind agent socket: {e}"),
            })?;
        let _ = std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(0o600));

        let file = file_id(&socket_path);
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let served = ring.clone();
        let task = tokio::spawn(async move {
            // They end with this task: nobody signs over a connection that outlived the agent.
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    Some(_) = connections.join_next() => {}
                    _ = shutdown_rx.changed() => break,
                    accepted = listener.accept() => {
                        let Ok((mut stream, _)) = accepted else { break };
                        let ring = ring.clone();
                        let confirm = confirm.clone();
                        connections.spawn(async move {
                            while let Ok(len) = stream.read_u32().await {
                                let len = len as usize;
                                if len == 0 || len > MAX_AGENT_MSG_LEN {
                                    break;
                                }
                                let mut buf = vec![0u8; len];
                                if stream.read_exact(&mut buf).await.is_err() {
                                    break;
                                }
                                let resp = ring.handle_message(&buf, confirm.as_ref());
                                let resp_len = u32::try_from(resp.len()).unwrap_or(0);
                                if stream.write_all(&resp_len.to_be_bytes()).await.is_err()
                                    || stream.write_all(&resp).await.is_err()
                                {
                                    break;
                                }
                            }
                        });
                    }
                }
            }
        });

        Ok(Self {
            socket_path,
            file,
            ring: served,
            shutdown_tx,
            task: Some(task),
        })
    }

    /// Path to the active Unix socket (suitable for `SSH_AUTH_SOCK`).
    #[must_use]
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }
}

#[cfg(unix)]
impl Drop for SshAgentServer {
    fn drop(&mut self) {
        self.ring.clear();
        let _ = self.shutdown_tx.send(true);
        if let Some(task) = self.task.take() {
            task.abort();
        }
        // Another one may have taken the place since.
        if self.file.is_some() && file_id(&self.socket_path) == self.file {
            let _ = std::fs::remove_file(&self.socket_path);
        }
    }
}

/// Which file is at `path`, whatever its name.
#[cfg(unix)]
fn file_id(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;

    let file = std::fs::symlink_metadata(path).ok()?;
    Some((file.dev(), file.ino()))
}

#[cfg(test)]
mod tests {
    use russh::keys::ssh_key::LineEnding;
    use russh::keys::ssh_key::private::{Ed25519Keypair, KeypairData};

    use super::*;

    #[test]
    fn agent_lists_and_signs_ed25519_with_confirmation() {
        let kp = Ed25519Keypair::from_seed(&[42u8; 32]);
        let key = PrivateKey::new(KeypairData::Ed25519(kp), "test-key").expect("create ed25519");
        let pem = SecretString::from(key.to_openssh(LineEnding::LF).unwrap().to_string());
        let pub_blob = key.public_key().to_bytes().unwrap();

        let ring = AgentKeyRing::new();
        let fp = ring.add_pem_key("test-key", &pem, None).unwrap();
        assert!(fp.starts_with("SHA256:"));
        assert_eq!(ring.len(), 1);

        // List identities
        let list_resp = ring.handle_message(&[SSH_AGENTC_REQUEST_IDENTITIES], None);
        assert_eq!(list_resp[0], SSH_AGENT_IDENTITIES_ANSWER);
        let count = u32::from_be_bytes([list_resp[1], list_resp[2], list_resp[3], list_resp[4]]);
        assert_eq!(count, 1);

        // Sign request
        let mut sign_req = vec![SSH_AGENTC_SIGN_REQUEST];
        write_ssh_bytes(&mut sign_req, &pub_blob);
        write_ssh_bytes(&mut sign_req, b"hello ssh challenge");
        sign_req.extend_from_slice(&0u32.to_be_bytes());

        // Denied by confirm callback -> failure
        let deny: SignConfirmFn = Arc::new(|_, _| false);
        let denied = ring.handle_message(&sign_req, Some(&deny));
        assert_eq!(denied, vec![SSH_AGENT_FAILURE]);

        // Approved -> valid signature response
        let allow: SignConfirmFn = Arc::new(|_, _| true);
        let signed = ring.handle_message(&sign_req, Some(&allow));
        assert_eq!(signed[0], SSH_AGENT_SIGN_RESPONSE);
        assert!(signed.len() > 20);
    }
    /// Any program of the user can write to the socket.
    #[cfg(unix)]
    #[tokio::test]
    async fn the_socket_is_private_and_survives_rubbish() {
        use std::os::unix::fs::PermissionsExt;
        use tokio::net::UnixStream;

        let key = PrivateKey::new(
            KeypairData::Ed25519(Ed25519Keypair::from_seed(&[7; 32])),
            "k",
        )
        .unwrap();
        let pem = SecretString::from(key.to_openssh(LineEnding::LF).unwrap().to_string());
        let ring = AgentKeyRing::new();
        ring.add_pem_key("k", &pem, None).unwrap();
        let dir = std::env::temp_dir().join(format!("acorn-agent-{}", std::process::id()));
        let server = SshAgentServer::bind(dir.join("s"), ring.clone(), None).unwrap();
        let path = server.socket_path().to_owned();
        let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&dir), mode(&path)), (0o700, 0o600));

        let mut sign = vec![SSH_AGENTC_SIGN_REQUEST];
        write_ssh_bytes(&mut sign, &key.public_key().to_bytes().unwrap());
        write_ssh_bytes(&mut sign, b"data");
        sign.extend([0; 4]);

        let mut client = UnixStream::connect(&path).await.unwrap();
        // Every request that was cut short, and one of an unknown kind.
        let cut = (1..sign.len()).map(|n| sign[..n].to_vec());
        for bad in cut.chain([vec![99]]) {
            assert_eq!(ask(&mut client, &bad).await, [SSH_AGENT_FAILURE]);
        }
        assert_eq!(ask(&mut client, &sign).await[0], SSH_AGENT_SIGN_RESPONSE);

        // After a lock, on a connection that was already open.
        ring.clear();
        assert!(ring.is_empty());
        assert_eq!(ask(&mut client, &sign).await, [SSH_AGENT_FAILURE]);

        // A length nobody should allocate: the agent hangs up.
        client.write_all(&u32::MAX.to_be_bytes()).await.unwrap();
        assert!(client.read_u32().await.is_err());

        // An agent that stops takes its keys and its open connections along.
        ring.add_pem_key("k", &pem, None).unwrap();
        let mut open = UnixStream::connect(&path).await.unwrap();
        assert_eq!(ask(&mut open, &sign).await[0], SSH_AGENT_SIGN_RESPONSE);
        drop(server);
        assert!(ring.is_empty());
        let end = tokio::time::timeout(std::time::Duration::from_secs(5), open.read_u32()).await;
        assert!(end.expect("the connection outlived the agent").is_err());
        assert!(!path.exists());

        // A folder that was there before keeps its rights.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        drop(SshAgentServer::bind(dir.join("s"), ring, None).unwrap());
        assert_eq!(mode(&dir), 0o755);

        // A running agent keeps its place, and one whose place was taken leaves the new one alone.
        let first = SshAgentServer::bind(dir.join("s"), AgentKeyRing::new(), None).unwrap();
        assert!(SshAgentServer::bind(dir.join("s"), AgentKeyRing::new(), None).is_err());
        assert!(UnixStream::connect(&path).await.is_ok());
        std::fs::remove_file(&path).unwrap();
        let second = SshAgentServer::bind(dir.join("s"), AgentKeyRing::new(), None).unwrap();
        drop(first);
        assert!(UnixStream::connect(&path).await.is_ok());
        drop(second);
        assert!(!path.exists());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[cfg(unix)]
    async fn ask(client: &mut tokio::net::UnixStream, request: &[u8]) -> Vec<u8> {
        let mut message = Vec::new();
        write_ssh_bytes(&mut message, request);
        client.write_all(&message).await.unwrap();
        let len = client.read_u32().await.unwrap();
        let mut answer = vec![0; len as usize];
        client.read_exact(&mut answer).await.unwrap();
        answer
    }
}
