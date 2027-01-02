//! SSH session manager: connection, authentication, ProxyJump, keepalive, and clean close.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use core_domain::{Credential, CredentialSecret, Hostname, MAX_JUMP_HOSTS, Port, Proxy, Username};
use russh::client::{self, AuthResult, Handle, Handler, KeyboardInteractiveAuthResponse, Msg};
use russh::keys::agent::client::{AgentClient, AgentStream};
use russh::keys::{
    Algorithm, Certificate, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKey,
    PublicKeyOrCertificate, decode_secret_key,
};
use russh::{
    Channel, ChannelMsg, ChannelOpenFailure, ChannelStream, Disconnect, MethodKind, MethodSet,
    Names, Preferred,
};
use secrecy::{ExposeSecret, SecretString};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::announce::{
    Announcement, LIST_TIMEOUT, MOST_KEYS, PROOF_TIMEOUT, ProvenUpdate, is_loopback,
    plan_key_update,
};
use crate::error::{ConnectError, HostKeyRejection, SshError};
use crate::hostkey::{HostKeyDecision, PresentedHostKey, TrustSnapshot, evaluate_host_key};
use crate::prompt::{
    AuthPromptField, AuthPromptKind, AuthPromptRequest, AuthPrompter, MAX_PROMPT_FIELDS,
    clean_text, is_password_challenge,
};
use crate::proxy::Keep;
use crate::shell::{DEFAULT_SHELL_CHANNEL_CAPACITY, ExecOutput, PtyRequest, Shell};

/// Authentication method for connecting to an SSH target or jump hop.
///
/// `Debug` is always redacted: secrets never appear in formatted output.
#[derive(Clone)]
pub enum AuthMethod {
    /// Built directly from a [`core_domain::CredentialSecret`].
    Credential(CredentialSecret),
    /// Private key paired with an OpenSSH user certificate (`*-cert.pub`).
    Certificate {
        /// PEM-encoded private key.
        private_key: SecretString,
        /// Optional passphrase protecting `private_key`.
        passphrase: Option<SecretString>,
        /// OpenSSH certificate text (`ssh-ed25519-cert-v01@openssh.com ...`).
        certificate: String,
    },
}

impl AuthMethod {
    /// Wrap a domain [`CredentialSecret`].
    #[must_use]
    pub fn from_credential(secret: CredentialSecret) -> Self {
        match secret {
            CredentialSecret::PrivateKey {
                private_key,
                passphrase,
                certificate: Some(certificate),
            } => Self::certificate(private_key, passphrase, certificate),
            other => Self::Credential(other),
        }
    }

    /// What to sign in to a host with. `None`: it has no credential, so the user's agent is asked.
    /// `Some(None)`: it has one that is gone. Then nothing is tried and the user is asked, because
    /// another key must not go to this server instead.
    #[must_use]
    pub fn of_host(credential: Option<Option<&Credential>>) -> Vec<Self> {
        match credential {
            None => vec![Self::agent()],
            Some(None) => Vec::new(),
            Some(Some(c)) => vec![Self::from_credential(c.secret.clone())],
        }
    }

    /// Password authentication.
    #[must_use]
    pub fn password(password: SecretString) -> Self {
        Self::Credential(CredentialSecret::Password { password })
    }

    /// Private key authentication (with optional passphrase).
    #[must_use]
    pub fn private_key(private_key: SecretString, passphrase: Option<SecretString>) -> Self {
        Self::Credential(CredentialSecret::PrivateKey {
            private_key,
            passphrase,
            certificate: None,
        })
    }

    /// System SSH agent (`SSH_AUTH_SOCK`).
    #[must_use]
    pub fn agent() -> Self {
        Self::Credential(CredentialSecret::Agent)
    }

    /// OpenSSH user certificate authentication.
    #[must_use]
    pub fn certificate(
        private_key: SecretString,
        passphrase: Option<SecretString>,
        certificate: String,
    ) -> Self {
        Self::Certificate {
            private_key,
            passphrase,
            certificate,
        }
    }

    /// Short, non-secret method name for logs and `ConnectError::AuthFailed`.
    #[must_use]
    pub fn method_name(&self) -> &'static str {
        match self {
            Self::Credential(c) => c.method(),
            Self::Certificate { .. } => "certificate",
        }
    }
}

impl From<CredentialSecret> for AuthMethod {
    fn from(secret: CredentialSecret) -> Self {
        Self::Credential(secret)
    }
}

impl fmt::Debug for AuthMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Credential(c) => f.debug_tuple("Credential").field(c).finish(),
            Self::Certificate { .. } => f
                .debug_struct("Certificate")
                .field("private_key", &"[REDACTED]")
                .field("passphrase", &"[REDACTED]")
                .field("certificate", &"[CERT]")
                .finish(),
        }
    }
}

/// One intermediate hop in a ProxyJump chain.
#[derive(Clone, Debug)]
pub struct JumpHop {
    /// Jump host DNS name or IP literal.
    pub host: Hostname,
    /// Jump host TCP port.
    pub port: Port,
    /// Login username on the jump host.
    pub username: Username,
    /// Authentication methods to try in order.
    pub auth: Vec<AuthMethod>,
}

/// Parameters required to establish an SSH session.
#[derive(Clone, Debug)]
pub struct ConnectTarget {
    /// Target host DNS name or IP literal.
    pub host: Hostname,
    /// Target TCP port.
    pub port: Port,
    /// Login username on the target host.
    pub username: Username,
    /// Authentication methods to try in order.
    pub auth: Vec<AuthMethod>,
    /// Optional ProxyJump chain, ordered first hop to last hop.
    pub jump_chain: Vec<JumpHop>,
}

/// Transport and session configuration for [`connect`].
#[derive(Clone, Debug)]
pub struct SshConfig {
    /// Timeout for TCP connect and SSH handshake per hop.
    pub connect_timeout: Duration,
    /// How long a server may take for one answer while signing in. The time the user takes to type
    /// doesn't count. That of a check on the server does, such as a push to a phone, and so does that
    /// of a window of the SSH agent.
    pub sign_in_timeout: Duration,
    /// Interval between SSH keepalive probes (`None` disables keepalives).
    pub keepalive_interval: Option<Duration>,
    /// Number of unanswered keepalives before disconnecting.
    pub keepalive_max: usize,
    /// Optional inactivity timeout after which `russh` closes the session.
    pub inactivity_timeout: Option<Duration>,
    /// Bounded channel capacity for [`crate::Shell`] events and commands.
    pub shell_channel_capacity: usize,
    /// Optional explicit SSH agent socket path. When `None`, uses `SSH_AUTH_SOCK`.
    pub agent_socket: Option<PathBuf>,
    /// Proxy for the first TCP connection, whether that is the target or a jump host.
    pub proxy: Option<Proxy>,
    /// Environment variables offered to the target's shells.
    pub env: BTreeMap<String, String>,
}

impl Default for SshConfig {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(15),
            // As long as OpenSSH's server waits by default (`LoginGraceTime`).
            sign_in_timeout: Duration::from_secs(120),
            keepalive_interval: Some(Duration::from_secs(15)),
            keepalive_max: 3,
            inactivity_timeout: None,
            shell_channel_capacity: DEFAULT_SHELL_CHANNEL_CAPACITY,
            agent_socket: None,
            proxy: None,
            env: BTreeMap::new(),
        }
    }
}

/// Negotiated cryptographic parameters recorded during SSH key exchange.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NegotiatedInfo {
    /// Whether `kex-strict-c-v00@openssh.com` (Terrapin mitigation) was negotiated.
    pub strict_kex: bool,
    /// Somebody on the line can remove the first messages unnoticed (Terrapin). That takes a server
    /// without `strict_kex`, and ChaCha20-Poly1305 in either direction. CBC isn't offered.
    pub open_to_terrapin: bool,
    /// Key exchange algorithm name.
    pub kex: String,
    /// Negotiated server host-key algorithm.
    pub host_key_alg: String,
    /// Client-to-server cipher name.
    pub cipher: String,
    /// Client-to-server MAC name.
    pub mac: String,
    /// Verified server host key `SHA256:...` fingerprint.
    pub host_fingerprint: String,
}

impl NegotiatedInfo {
    /// Whether a recording of this connection stays closed to a future quantum computer. That
    /// depends on the key exchange alone.
    #[must_use]
    pub fn quantum_safe(&self) -> bool {
        self.kex.starts_with("mlkem") || self.kex.starts_with("sntrup761")
    }
}

/// Build the `russh` algorithm preference table: `russh` defaults with SHA-1 `ssh-rsa`
/// signatures removed and strict-KEX kept enabled.
///
/// AES comes first. With a server that has no strict key exchange, somebody on the line can remove
/// its first messages unnoticed if the cipher is ChaCha20-Poly1305 (Terrapin, CVE-2023-48795), and
/// what a server has is only known once our list is sent.
#[must_use]
pub fn build_preferred_algorithms() -> Preferred {
    let mut pref = Preferred::default();
    let filtered_keys: Vec<Algorithm> = pref
        .key
        .iter()
        .filter(|alg| !matches!(alg, Algorithm::Rsa { hash: None }))
        .cloned()
        .collect();
    pref.key = Cow::Owned(filtered_keys);
    pref.cipher
        .to_mut()
        .sort_by_key(|c| *c == russh::cipher::CHACHA20_POLY1305);
    pref
}

type RejectionSlot = Arc<Mutex<Option<HostKeyRejection>>>;
type NegotiatedSlot = Arc<Mutex<Option<NegotiatedInfo>>>;
type RemoteForwardTable = Arc<Mutex<HashMap<u32, RemoteForward>>>;

/// What a plain [`Session::exec`] may print, and for how long it may run.
const EXEC_MAX_BYTES: usize = 1024 * 1024;
const EXEC_TIMEOUT: Duration = Duration::from_secs(60);

/// Where connections to a port on the server go. Dropping it ends them.
struct RemoteForward {
    host: String,
    port: u16,
    connections: JoinSet<()>,
}

impl RemoteForward {
    fn serve(&mut self, channel: Channel<Msg>, reply: client::ChannelOpenHandle) {
        while self.connections.try_join_next().is_some() {}
        let (host, port) = (self.host.clone(), self.port);
        self.connections.spawn(async move {
            match TcpStream::connect((host.as_str(), port)).await {
                Ok(mut local) => {
                    crate::proxy::at_once(&local);
                    reply.accept().await;
                    let mut remote = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut local, &mut remote).await;
                }
                Err(_) => reply.reject(ChannelOpenFailure::ConnectFailed).await,
            }
        });
    }
}

struct ClientHandler {
    host: Hostname,
    port: Port,
    trust: Arc<TrustSnapshot>,
    rejection: RejectionSlot,
    host_fingerprint: Arc<Mutex<Option<String>>>,
    negotiated: NegotiatedSlot,
    remote_forwards: RemoteForwardTable,
    announced: watch::Sender<Option<Announced>>,
}

impl ClientHandler {
    fn new(
        host: Hostname,
        port: Port,
        trust: Arc<TrustSnapshot>,
    ) -> (
        Self,
        RejectionSlot,
        NegotiatedSlot,
        RemoteForwardTable,
        watch::Receiver<Option<Announced>>,
    ) {
        let (announced, list) = watch::channel(None);
        let rejection = Arc::new(Mutex::new(None));
        let host_fingerprint = Arc::new(Mutex::new(None));
        let negotiated = Arc::new(Mutex::new(None));
        let remote_forwards = Arc::new(Mutex::new(HashMap::new()));
        let handler = Self {
            host,
            port,
            trust,
            rejection: Arc::clone(&rejection),
            host_fingerprint,
            negotiated: Arc::clone(&negotiated),
            remote_forwards: Arc::clone(&remote_forwards),
            announced,
        };
        (handler, rejection, negotiated, remote_forwards, list)
    }
}

impl Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let Some(presented) = PresentedHostKey::from_russh(server_public_key, self.host.as_str())
        else {
            tracing::warn!(
                port = self.port.get(),
                "failed to decode presented host key"
            );
            return Ok(false);
        };

        let decision = evaluate_host_key(self.host.as_str(), self.port, &presented, &self.trust);
        match decision {
            HostKeyDecision::Trusted => {
                tracing::debug!(
                    host = %self.host,
                    port = self.port.get(),
                    fingerprint = %presented.fingerprint,
                    "host key trusted"
                );
                if let Ok(mut guard) = self.host_fingerprint.lock() {
                    *guard = Some(presented.fingerprint);
                }
                Ok(true)
            }
            other => {
                tracing::warn!(
                    port = self.port.get(),
                    algorithm = %presented.algorithm,
                    "host key rejected"
                );
                let rej = HostKeyRejection {
                    server: self.trust.server_at(self.host.as_str(), self.port),
                    host: self.host.clone(),
                    port: self.port,
                    decision: other,
                    algorithm: presented.algorithm,
                    public_key: presented.public_key,
                };
                if let Ok(mut guard) = self.rejection.lock() {
                    *guard = Some(rej);
                }
                Ok(false)
            }
        }
    }

    async fn kex_done(
        &mut self,
        _shared_secret: Option<&[u8]>,
        names: &Names,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let fp = self
            .host_fingerprint
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_default();
        let info = NegotiatedInfo {
            strict_kex: names.strict_kex(),
            open_to_terrapin: !names.strict_kex()
                && [&names.client_cipher, &names.server_cipher]
                    .into_iter()
                    .any(|c| *c == russh::cipher::CHACHA20_POLY1305),
            kex: names.kex.as_ref().to_owned(),
            host_key_alg: names.key.to_string(),
            cipher: names.client_cipher.as_ref().to_owned(),
            mac: names.client_mac.as_ref().to_owned(),
            host_fingerprint: fp,
        };
        tracing::info!(
            strict_kex = info.strict_kex,
            kex = %info.kex,
            cipher = %info.cipher,
            "ssh key exchange complete"
        );
        if let Ok(mut guard) = self.negotiated.lock() {
            *guard = Some(info);
        }
        Ok(())
    }

    /// Only kept. Proving them in here would wait for itself. A second list is ignored, and so is
    /// one that is too long.
    async fn openssh_ext_host_keys_announced(
        &mut self,
        mut keys: Vec<PublicKey>,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        if keys.len() > MOST_KEYS {
            keys.clear();
        }
        self.announced.send_if_modified(|slot| {
            let first = slot.is_none();
            if first {
                *slot = Some(keys.into());
            }
            first
        });
        Ok(())
    }

    /// Accepted only for a port we asked the server to listen on, and only once the target here
    /// has answered. Dropping `reply` refuses the channel. russh refuses every other kind of
    /// channel by itself, and more than `Config::max_channels` of this one.
    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: Channel<Msg>,
        _connected_address: &str,
        connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        if let Ok(mut forwards) = self.remote_forwards.lock()
            && let Some(forward) = forwards.get_mut(&connected_port)
        {
            forward.serve(channel, reply);
        }
        Ok(())
    }
}

/// An authenticated, host-key-verified SSH session.
///
/// Holds any intermediate ProxyJump handles alive for the lifetime of the session and
/// closes them cleanly on [`Session::disconnect`].
pub struct Session {
    handle: Handle<ClientHandler>,
    jump_handles: Vec<Handle<ClientHandler>>,
    negotiated: Arc<Mutex<Option<NegotiatedInfo>>>,
    remote_forwards: RemoteForwardTable,
    announced: watch::Receiver<Option<Announced>>,
    shell_channel_capacity: usize,
    env: BTreeMap<String, String>,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("jump_hops", &self.jump_handles.len())
            .field("negotiated", &self.negotiated_info())
            .finish()
    }
}

impl Session {
    /// Negotiated KEX/cipher/MAC metadata from the handshake, if available.
    #[must_use]
    pub fn negotiated_info(&self) -> Option<NegotiatedInfo> {
        self.negotiated.lock().ok().and_then(|g| g.clone())
    }

    /// Wait a moment for the server's list of host keys, and let it prove those that are new.
    /// `host` and `port` are those that were dialled, `trust` what the connection was made with.
    ///
    /// `None` if there is nothing to say: no list, nothing new on it, or one that breaks a rule.
    /// A proof that fails is `None` too, and the connection goes on.
    pub async fn announced_keys(
        &self,
        host: &Hostname,
        port: Port,
        trust: &TrustSnapshot,
    ) -> Option<Announcement> {
        let host = host.as_str();
        if !self.jump_handles.is_empty() && is_loopback(host) {
            return None;
        }
        let mut list = self.announced.clone();
        let listed = tokio::time::timeout(LIST_TIMEOUT, list.wait_for(Option::is_some)).await;
        let keys = listed.ok()?.ok()?.clone()?;
        let opened_by = self.negotiated_info()?.host_fingerprint;
        let plan = match plan_key_update(host, port, &opened_by, &keys, trust) {
            Ok(plan) => plan?,
            Err(fingerprint) => return Some(Announcement::HasRevoked { fingerprint }),
        };
        if !plan.new.is_empty() {
            let proof = self.handle.hostkeys_prove(plan.new.clone());
            match tokio::time::timeout(PROOF_TIMEOUT, proof).await {
                Ok(Ok(())) => {}
                _ => {
                    tracing::warn!("the server didn't prove the host keys it announced");
                    return None;
                }
            }
        }
        let opened_by = keys
            .iter()
            .filter_map(PresentedHostKey::of_key)
            .find(|k| k.fingerprint == opened_by)?;
        ProvenUpdate::new(host, port, opened_by, plan, trust)
            .map(|update| Announcement::Update(Box::new(update)))
    }

    async fn session_channel(&self, limit: Duration) -> Result<Channel<Msg>, SshError> {
        let message = match tokio::time::timeout(limit, self.handle.channel_open_session()).await {
            Ok(Ok(channel)) => return Ok(channel),
            Ok(Err(e)) => return Err(channel_error(e)),
            Err(_) => "the server didn't answer".to_owned(),
        };
        Err(SshError::Channel { message })
    }

    /// Open an interactive PTY shell on this session.
    ///
    /// Agent forwarding is never requested.
    ///
    /// # Errors
    /// Returns [`SshError`] if opening the channel, requesting the PTY, or starting the
    /// shell fails.
    pub async fn open_shell(&self, pty: PtyRequest) -> Result<Shell, SshError> {
        let channel = self.session_channel(EXEC_TIMEOUT).await?;
        channel
            .request_pty(true, &pty.term, pty.cols, pty.rows, 0, 0, &[])
            .await
            .map_err(channel_error)?;
        for (name, value) in &self.env {
            // No answer is asked for: most servers allow few names, and that is no error.
            channel
                .set_env(false, name, value)
                .await
                .map_err(channel_error)?;
        }
        channel.request_shell(true).await.map_err(channel_error)?;
        tracing::debug!(cols = pty.cols, rows = pty.rows, "opened interactive shell");
        Ok(Shell::spawn(channel, self.shell_channel_capacity))
    }

    /// Execute a single non-interactive command and collect stdout, stderr, and exit status.
    /// It gets a minute and may print 1 MiB; see [`Session::exec_bounded`] for other limits.
    ///
    /// # Errors
    /// As [`Session::exec_bounded`].
    pub async fn exec(&self, command: &str) -> Result<ExecOutput, SshError> {
        self.exec_bounded(command, EXEC_MAX_BYTES, EXEC_TIMEOUT)
            .await
    }

    /// Run a command that may misbehave: it has to finish within `limit` and print at most
    /// `max_bytes`, or its channel is closed.
    ///
    /// # Errors
    /// Returns [`SshError::Channel`] if a limit is reached or the channel fails.
    pub async fn exec_bounded(
        &self,
        command: &str,
        max_bytes: usize,
        limit: std::time::Duration,
    ) -> Result<ExecOutput, SshError> {
        let fail = |message: String| SshError::Channel { message };
        let by = tokio::time::Instant::now() + limit;
        let mut channel = self.session_channel(limit).await?;
        let mut out = ExecOutput {
            stdout: Vec::new(),
            stderr: Vec::new(),
            exit_status: None,
        };
        let run = async {
            channel.exec(true, command).await.map_err(channel_error)?;
            while let Some(msg) = channel.wait().await {
                match msg {
                    ChannelMsg::Data { data } => out.stdout.extend_from_slice(&data),
                    ChannelMsg::ExtendedData { data, .. } => out.stderr.extend_from_slice(&data),
                    ChannelMsg::ExitStatus { exit_status } => out.exit_status = Some(exit_status),
                    ChannelMsg::Failure => {
                        return Err(fail("the server refused to run the command".to_owned()));
                    }
                    ChannelMsg::Close => break,
                    _ => {}
                }
                if out.stdout.len() + out.stderr.len() > max_bytes {
                    return Err(fail("the command printed too much".to_owned()));
                }
            }
            Ok(())
        };
        let result = tokio::time::timeout_at(by, run).await.unwrap_or_else(|_| {
            Err(fail(format!(
                "the command didn't finish within {} seconds",
                limit.as_secs()
            )))
        });
        if result.is_err() {
            let _ = channel.close().await;
        }
        result.map(|()| out)
    }

    /// Open a `direct-tcpip` forwarding stream through this SSH session.
    ///
    /// # Errors
    /// Returns [`SshError::Channel`] if the server refuses or fails to open the channel.
    pub async fn open_direct_tcpip(
        &self,
        target_host: &str,
        target_port: u32,
        originator_addr: &str,
        originator_port: u32,
    ) -> Result<ChannelStream<Msg>, SshError> {
        let asked = self.handle.channel_open_direct_tcpip(
            target_host,
            target_port,
            originator_addr,
            originator_port,
        );
        let channel = in_time(asked).await?;
        Ok(channel.into_stream())
    }

    /// Open an SFTP subsystem stream on this SSH session (consumed by `core-sftp`).
    ///
    /// # Errors
    /// Returns [`SshError::Channel`] if opening the session channel or starting the `sftp`
    /// subsystem fails.
    pub async fn open_sftp_stream(&self) -> Result<ChannelStream<Msg>, SshError> {
        let mut channel = self.session_channel(EXEC_TIMEOUT).await?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(channel_error)?;
        // Nothing but the answer can come here: an SFTP server speaks only when spoken to.
        let started = async {
            loop {
                match channel.wait().await {
                    Some(ChannelMsg::Success) => return true,
                    Some(ChannelMsg::Failure | ChannelMsg::Close | ChannelMsg::Eof) | None => {
                        return false;
                    }
                    Some(_) => {}
                }
            }
        };
        match tokio::time::timeout(EXEC_TIMEOUT, started).await {
            Ok(true) => Ok(channel.into_stream()),
            _ => Err(SshError::Channel {
                message: "the server offers no file access (SFTP)".to_owned(),
            }),
        }
    }

    /// Request a remote TCP port forward (`-R`) on the SSH server, routing incoming
    /// connections to `local_target_host:local_target_port`.
    ///
    /// Returns the actual port bound on the remote server (useful when `remote_port == 0`).
    ///
    /// # Errors
    /// Returns [`SshError::Channel`] if the server rejects the `tcpip-forward` request.
    pub async fn register_remote_forward(
        &self,
        remote_bind_addr: &str,
        remote_port: u32,
        local_target_host: String,
        local_target_port: u16,
    ) -> Result<u32, SshError> {
        // The server names only the port for sure when a connection comes, not the address as it
        // was written here. Two tunnels on one port would hand connections to the wrong target.
        let taken = |map: &HashMap<u32, RemoteForward>| map.contains_key(&remote_port);
        if self.remote_forwards.lock().is_ok_and(|map| taken(&map)) {
            return Err(SshError::Channel {
                message: format!(
                    "this connection already forwards port {remote_port} of the server"
                ),
            });
        }
        let bound_port = in_time(self.handle.tcpip_forward(remote_bind_addr, remote_port)).await?;
        let actual_port = if bound_port == 0 {
            remote_port
        } else {
            bound_port
        };
        if let Ok(mut map) = self.remote_forwards.lock() {
            // The server may name another port than it was asked for.
            if map.contains_key(&actual_port) {
                return Err(SshError::Channel {
                    message: format!("the server gave port {actual_port} to two tunnels"),
                });
            }
            map.insert(
                actual_port,
                RemoteForward {
                    host: local_target_host,
                    port: local_target_port,
                    connections: JoinSet::new(),
                },
            );
        }
        Ok(actual_port)
    }

    /// Cancel a previously registered remote TCP port forward.
    ///
    /// # Errors
    /// Returns [`SshError::Channel`] if cancelling fails.
    pub async fn cancel_remote_forward(
        &self,
        remote_bind_addr: &str,
        remote_port: u32,
    ) -> Result<(), SshError> {
        if let Ok(mut map) = self.remote_forwards.lock() {
            map.remove(&remote_port);
        }
        in_time(
            self.handle
                .cancel_tcpip_forward(remote_bind_addr, remote_port),
        )
        .await
    }

    /// Close the connection under everything that still uses it: shells, copies, tunnels.
    ///
    /// Dropping a session is not enough for that, because each of those keeps it alive.
    pub async fn close(&self) {
        if let Ok(mut forwards) = self.remote_forwards.lock() {
            forwards.clear();
        }
        for handle in std::iter::once(&self.handle).chain(self.jump_handles.iter().rev()) {
            let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
        }
    }

    /// Cleanly disconnect the session and all intermediate ProxyJump hops.
    ///
    /// # Errors
    /// Returns [`SshError`] if disconnecting the primary handle fails.
    pub async fn disconnect(self) -> Result<(), SshError> {
        let primary = self
            .handle
            .disconnect(Disconnect::ByApplication, "", "en")
            .await;
        for hop in self.jump_handles.into_iter().rev() {
            let _ = hop.disconnect(Disconnect::ByApplication, "", "en").await;
        }
        primary.map_err(|e| SshError::Protocol {
            message: clean_text(&e.to_string()),
        })
    }
}

/// Establish a host-key-verified, authenticated SSH session.
///
/// Every hop in `target.jump_chain` and the final target are independently verified
/// against `trust`. On `Unknown`, `Mismatch`, or `Revoked`, the connection is aborted
/// immediately before any authentication is attempted, and [`ConnectError::HostKeyRejected`]
/// carries the decision and presented key blob.
///
/// # Errors
/// Returns [`ConnectError`] on transport, timeout, host-key rejection, key parsing, or
/// authentication failure.
pub async fn connect(
    target: &ConnectTarget,
    trust: &TrustSnapshot,
    config: &SshConfig,
) -> Result<Session, ConnectError> {
    connect_all(target, trust, config, None, &AtomicUsize::new(0)).await
}

/// Like [`connect`], but asks `prompter` when the configured methods are not enough:
/// for a password, or for each step of a keyboard-interactive (2FA) challenge.
///
/// Host keys are verified before anything is asked. Prompts name the hop that is
/// asking, so a jump host's password is never confused with the target's.
///
/// # Errors
/// As [`connect`], plus [`ConnectError::AuthCancelled`] if the user dismisses a prompt.
pub async fn connect_interactive(
    target: &ConnectTarget,
    trust: &TrustSnapshot,
    config: &SshConfig,
    prompter: &dyn AuthPrompter,
) -> Result<Session, ConnectError> {
    connect_interactive_at(target, trust, config, prompter, &AtomicUsize::new(0)).await
}

/// [`connect_interactive`], with `stop` always telling how far it got: the number of the jump host
/// that is being connected to, or the length of the chain for the target itself. After an error,
/// that is the stop that failed, and all before it had answered.
///
/// # Errors
/// As [`connect_interactive`].
pub async fn connect_interactive_at(
    target: &ConnectTarget,
    trust: &TrustSnapshot,
    config: &SshConfig,
    prompter: &dyn AuthPrompter,
    stop: &AtomicUsize,
) -> Result<Session, ConnectError> {
    connect_all(target, trust, config, Some(prompter), stop).await
}

async fn connect_all(
    target: &ConnectTarget,
    trust: &TrustSnapshot,
    config: &SshConfig,
    prompter: Option<&dyn AuthPrompter>,
    stop: &AtomicUsize,
) -> Result<Session, ConnectError> {
    if target.jump_chain.len() > MAX_JUMP_HOSTS {
        return Err(ConnectError::TooManyJumpHops {
            max: MAX_JUMP_HOSTS,
        });
    }

    let trust = Arc::new(trust.clone());
    let mut jump_handles: Vec<Handle<ClientHandler>> = Vec::with_capacity(target.jump_chain.len());
    // Until the whole way stands, every line on it ends with this future. A server can keep russh
    // busy so that it doesn't even hear that it should hang up.
    let mut lines: Vec<Keep> = Vec::new();

    tracing::info!(
        port = target.port.get(),
        jump_hops = target.jump_chain.len(),
        "connecting ssh session"
    );

    for (idx, hop) in target.jump_chain.iter().enumerate() {
        stop.store(idx, Ordering::Relaxed);
        tracing::debug!(hop = idx, host = %hop.host, port = hop.port.get(), "connecting jump hop");
        let res = connect_one_hop(
            jump_handles.last(),
            HopContext {
                host: &hop.host,
                port: hop.port,
                username: &hop.username,
                index: Some(idx),
                prompter,
            },
            &hop.auth,
            Arc::clone(&trust),
            config,
        )
        .await;
        match res {
            Ok((handle, keep, ..)) => {
                jump_handles.push(handle);
                lines.push(keep);
            }
            Err(err) => {
                disconnect_all(jump_handles).await;
                return Err(err);
            }
        }
    }

    stop.store(target.jump_chain.len(), Ordering::Relaxed);
    tracing::debug!(host = %target.host, port = target.port.get(), "connecting target host");
    let res = connect_one_hop(
        jump_handles.last(),
        HopContext {
            host: &target.host,
            port: target.port,
            username: &target.username,
            index: None,
            prompter,
        },
        &target.auth,
        trust,
        config,
    )
    .await;

    match res {
        Ok((handle, keep, negotiated, remote_forwards, announced)) => {
            lines.push(keep);
            lines.into_iter().for_each(Keep::it);
            Ok(Session {
                handle,
                jump_handles,
                negotiated,
                remote_forwards,
                announced,
                shell_channel_capacity: config.shell_channel_capacity,
                env: config.env.clone(),
            })
        }
        Err(err) => {
            disconnect_all(jump_handles).await;
            Err(err)
        }
    }
}

/// Ask for the key types first that this server is known by, as OpenSSH does. Else a server that
/// has got another key beside the trusted one looks as if its key had changed.
fn known_types_first(preferred: &mut Preferred, known: &[String]) {
    preferred.key.to_mut().sort_by_key(|a| {
        let is_known = known
            .iter()
            .any(|k| *k == a.to_string() || (k == "ssh-rsa" && matches!(a, Algorithm::Rsa { .. })));
        !is_known
    });
}

fn build_russh_config(config: &SshConfig) -> client::Config {
    let mut russh = client::Config::default();
    russh.preferred = build_preferred_algorithms();
    russh.keepalive_interval = config.keepalive_interval;
    russh.keepalive_max = config.keepalive_max;
    russh.inactivity_timeout = config.inactivity_timeout;
    // `russh.nodelay` would do nothing: we hand russh an open connection. See `proxy::at_once`.
    russh
}

/// The keys a server listed.
type Announced = Arc<[PublicKey]>;

type HopConnection = (
    Handle<ClientHandler>,
    Keep,
    NegotiatedSlot,
    RemoteForwardTable,
    watch::Receiver<Option<Announced>>,
);

async fn connect_one_hop(
    via: Option<&Handle<ClientHandler>>,
    hop: HopContext<'_>,
    auth: &[AuthMethod],
    trust: Arc<TrustSnapshot>,
    config: &SshConfig,
) -> Result<HopConnection, ConnectError> {
    let mut skip_agent = false;
    loop {
        let (mut handle, keep, negotiated, remote_forwards, announced) =
            handshake(via, hop, Arc::clone(&trust), config).await?;
        match authenticate(&mut handle, hop, auth, config, skip_agent).await {
            Ok(()) => return Ok((handle, keep, negotiated, remote_forwards, announced)),
            // The agent used up the server's MaxAuthTries. Start over without it so
            // the user still gets to sign in another way.
            Err(ConnectError::AgentKeysExhausted { tried })
                if !skip_agent && (hop.prompter.is_some() || auth.len() > 1) =>
            {
                tracing::info!(
                    tried,
                    "agent keys exhausted the server's limit; reconnecting"
                );
                skip_agent = true;
            }
            Err(err) => {
                disconnect_all(vec![handle]).await;
                return Err(err);
            }
        }
    }
}

async fn handshake(
    via: Option<&Handle<ClientHandler>>,
    hop: HopContext<'_>,
    trust: Arc<TrustSnapshot>,
    config: &SshConfig,
) -> Result<HopConnection, ConnectError> {
    let HopContext { host, port, .. } = hop;
    let mut russh_cfg = build_russh_config(config);
    known_types_first(
        &mut russh_cfg.preferred,
        &trust.known_algorithms(host.as_str(), port),
    );
    let russh_cfg = Arc::new(russh_cfg);
    let (handler, rejection, negotiated, remote_forwards, announced) =
        ClientHandler::new(host.clone(), port, trust);

    let connect_fut = async {
        match via {
            None => {
                let tcp = crate::proxy::dial(config.proxy.as_ref(), host, port)
                    .await
                    .map_err(|message| ConnectError::Transport { message })?;
                talk(russh_cfg, tcp, handler, &rejection).await
            }
            Some(jump) => {
                let direct = jump
                    .channel_open_direct_tcpip(host.as_str(), u32::from(port.get()), "127.0.0.1", 0)
                    .await
                    .map_err(|e| ConnectError::Transport {
                        message: clean_text(&format!("direct-tcpip channel failed: {e}")),
                    })?;
                talk(russh_cfg, direct.into_stream(), handler, &rejection).await
            }
        }
    };

    let (handle, keep) = tokio::time::timeout(config.connect_timeout, connect_fut)
        .await
        .map_err(|_| ConnectError::Timeout)??;
    Ok((handle, keep, negotiated, remote_forwards, announced))
}

/// The key exchange. Dropping this future ends the connection, and so does dropping `Keep` later.
async fn talk<S>(
    config: Arc<client::Config>,
    stream: S,
    handler: ClientHandler,
    rejection: &RejectionSlot,
) -> Result<(Handle<ClientHandler>, Keep), ConnectError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (line, keep) = crate::proxy::Line::new(stream);
    let handle = client::connect_stream(config, line, handler)
        .await
        .map_err(|e| map_handshake_error(e, rejection))?;
    Ok((handle, keep))
}

fn map_handshake_error(
    err: russh::Error,
    rejection: &Arc<Mutex<Option<HostKeyRejection>>>,
) -> ConnectError {
    if let Ok(mut guard) = rejection.lock()
        && let Some(rej) = guard.take()
    {
        return ConnectError::HostKeyRejected(Box::new(rej));
    }
    protocol_error(err)
}

/// Prompts and failed rounds allowed per hop, like OpenSSH's `NumberOfPasswordPrompts`.
const MAX_PROMPT_ATTEMPTS: u32 = 3;
/// Upper bound on challenge rounds in one keyboard-interactive exchange.
const MAX_CHALLENGE_ROUNDS: usize = 16;

/// Where one hop is, for prompts.
#[derive(Clone, Copy)]
struct HopContext<'a> {
    host: &'a Hostname,
    port: Port,
    username: &'a Username,
    index: Option<usize>,
    prompter: Option<&'a dyn AuthPrompter>,
}

impl HopContext<'_> {
    async fn ask(
        &self,
        kind: AuthPromptKind,
        title: String,
        instructions: String,
        fields: Vec<AuthPromptField>,
        attempt: u32,
    ) -> Result<Vec<SecretString>, ConnectError> {
        let prompter = self.prompter.ok_or(ConnectError::AuthCancelled)?;
        let expected = fields.len();
        let answers = prompter
            .prompt(AuthPromptRequest {
                host: self.host.clone(),
                port: self.port,
                username: self.username.clone(),
                hop: self.index,
                kind,
                title,
                instructions,
                fields,
                attempt,
            })
            .await
            .ok_or(ConnectError::AuthCancelled)?;
        if answers.len() != expected {
            return Err(ConnectError::Protocol {
                message: "wrong number of answers to an authentication prompt".to_owned(),
            });
        }
        Ok(answers)
    }
}

/// What the server said after an authentication attempt.
enum Step {
    Success,
    Rejected {
        remaining: MethodSet,
        /// The method was accepted, but another factor is still required.
        partial: bool,
    },
}

impl From<AuthResult> for Step {
    fn from(result: AuthResult) -> Self {
        match result {
            AuthResult::Success => Self::Success,
            AuthResult::Failure {
                remaining_methods,
                partial_success,
            } => Self::Rejected {
                remaining: remaining_methods,
                partial: partial_success,
            },
        }
    }
}

/// The text can hold what the server said of itself.
fn channel_error(err: russh::Error) -> SshError {
    SshError::Channel {
        message: clean_text(&err.to_string()),
    }
}

/// An answer that a tunnel waits for.
async fn in_time<T>(asked: impl Future<Output = Result<T, russh::Error>>) -> Result<T, SshError> {
    match tokio::time::timeout(EXEC_TIMEOUT, asked).await {
        Ok(answer) => answer.map_err(channel_error),
        Err(_) => Err(SshError::Channel {
            message: "the server didn't answer".to_owned(),
        }),
    }
}

/// The text can hold what the server said of itself.
fn protocol_error(err: russh::Error) -> ConnectError {
    ConnectError::Protocol {
        message: clean_text(&err.to_string()),
    }
}

/// What the server says, if it says something in time.
async fn answer<T>(
    limit: Duration,
    asked: impl Future<Output = Result<T, russh::Error>>,
) -> Result<T, ConnectError> {
    tokio::time::timeout(limit, asked)
        .await
        .map_err(|_| ConnectError::SignInTimeout)?
        .map_err(protocol_error)
}

async fn authenticate(
    handle: &mut Handle<ClientHandler>,
    hop: HopContext<'_>,
    methods: &[AuthMethod],
    config: &SshConfig,
    skip_agent: bool,
) -> Result<(), ConnectError> {
    let username = hop.username.as_str();
    let limit = config.sign_in_timeout;
    let mut methods_tried = Vec::with_capacity(methods.len());
    // What the server still accepts; unknown until it has rejected something.
    let mut remaining: Option<MethodSet> = None;

    for method in methods {
        let name = method.method_name();
        methods_tried.push(name);
        tracing::info!(method = name, "attempting ssh auth");

        let step = match method {
            AuthMethod::Credential(CredentialSecret::Password { password }) => {
                let step = answer(
                    limit,
                    handle.authenticate_password(username, password.expose_secret()),
                )
                .await?
                .into();
                match step {
                    // Many PAM servers only take passwords as a challenge.
                    Step::Rejected {
                        ref remaining,
                        partial: false,
                    } if !remaining.contains(&MethodKind::Password)
                        && remaining.contains(&MethodKind::KeyboardInteractive) =>
                    {
                        keyboard_interactive(handle, hop, Some(password), 1, limit)
                            .await?
                            .step
                    }
                    other => other,
                }
            }
            AuthMethod::Credential(CredentialSecret::PrivateKey {
                private_key,
                passphrase,
                ..
            }) => {
                let key = decode_key(private_key, passphrase.as_ref())?;
                let hash_alg = select_hash_alg(handle, key.algorithm(), limit).await?;
                let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg);
                answer(limit, handle.authenticate_publickey(username, key))
                    .await?
                    .into()
            }
            AuthMethod::Credential(CredentialSecret::Agent) => {
                if skip_agent {
                    continue;
                }
                match authenticate_with_agent(handle, username, config).await? {
                    Some(step) => step,
                    None => continue,
                }
            }
            AuthMethod::Certificate {
                private_key,
                passphrase,
                certificate,
            } => {
                let key = decode_key(private_key, passphrase.as_ref())?;
                let cert = Certificate::from_openssh(certificate).map_err(|_| {
                    ConnectError::InvalidKey {
                        reason: "failed to parse openssh certificate",
                    }
                })?;
                let hash_alg = select_hash_alg(handle, key.algorithm(), limit).await?;
                let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg);
                answer(limit, handle.authenticate_openssh_cert(username, key, cert))
                    .await?
                    .into()
            }
        };

        match step {
            Step::Success => {
                tracing::info!(method = name, "ssh auth succeeded");
                return Ok(());
            }
            Step::Rejected {
                remaining: left, ..
            } => remaining = Some(left),
        }
    }

    if hop.prompter.is_some() {
        return prompt_until_done(handle, hop, remaining, methods_tried, limit).await;
    }
    tracing::warn!(?methods_tried, "ssh auth failed");
    Err(ConnectError::AuthFailed { methods_tried })
}

/// Ask the user for whatever the server still accepts, up to [`MAX_PROMPT_ATTEMPTS`].
async fn prompt_until_done(
    handle: &mut Handle<ClientHandler>,
    hop: HopContext<'_>,
    remaining: Option<MethodSet>,
    mut methods_tried: Vec<&'static str>,
    limit: Duration,
) -> Result<(), ConnectError> {
    let mut remaining = match remaining {
        Some(r) => r,
        // Nothing was tried yet, so ask the server what it accepts.
        None => match answer(limit, handle.authenticate_none(hop.username.as_str()))
            .await?
            .into()
        {
            Step::Success => return Ok(()),
            Step::Rejected { remaining, .. } => remaining,
        },
    };
    let mut attempt = 1;
    let mut factors = 0;
    // A server may list keyboard-interactive and then refuse it without asking anything.
    let mut challenge_works = true;

    while attempt <= MAX_PROMPT_ATTEMPTS && factors < MAX_CHALLENGE_ROUNDS {
        // Same preference as OpenSSH: the challenge can carry a second factor.
        let step = if challenge_works && remaining.contains(&MethodKind::KeyboardInteractive) {
            let outcome = keyboard_interactive(handle, hop, None, attempt, limit).await?;
            if !outcome.asked && !matches!(outcome.step, Step::Success) {
                challenge_works = false;
                continue;
            }
            note(&mut methods_tried, "keyboard-interactive");
            outcome.step
        } else if remaining.contains(&MethodKind::Password) {
            note(&mut methods_tried, "password");
            let fields = vec![AuthPromptField {
                label: "Password".to_owned(),
                echo: false,
            }];
            let answers = hop
                .ask(
                    AuthPromptKind::Password,
                    String::new(),
                    String::new(),
                    fields,
                    attempt,
                )
                .await?;
            let password = answers.first().map_or("", ExposeSecret::expose_secret);
            let sent = handle.authenticate_password(hop.username.as_str(), password);
            answer(limit, sent).await?.into()
        } else {
            break;
        };

        match step {
            Step::Success => {
                tracing::info!("interactive ssh auth succeeded");
                return Ok(());
            }
            Step::Rejected {
                remaining: left,
                partial,
            } => {
                remaining = left;
                if partial {
                    attempt = 1;
                    factors += 1;
                } else {
                    attempt += 1;
                }
            }
        }
    }
    tracing::warn!(?methods_tried, "interactive ssh auth failed");
    Err(ConnectError::AuthFailed { methods_tried })
}

fn note(methods: &mut Vec<&'static str>, name: &'static str) {
    if !methods.contains(&name) {
        methods.push(name);
    }
}

struct ChallengeOutcome {
    step: Step,
    /// Whether the server asked for anything at all.
    asked: bool,
}

/// Run one keyboard-interactive exchange. `stored` answers the first plain password
/// challenge; everything else goes to the user.
async fn keyboard_interactive(
    handle: &mut Handle<ClientHandler>,
    hop: HopContext<'_>,
    mut stored: Option<&SecretString>,
    attempt: u32,
    limit: Duration,
) -> Result<ChallengeOutcome, ConnectError> {
    let mut asked = false;
    let started =
        handle.authenticate_keyboard_interactive_start(hop.username.as_str(), None::<String>);
    let mut response = answer(limit, started).await?;

    for _ in 0..MAX_CHALLENGE_ROUNDS {
        let (name, instructions, prompts) = match response {
            KeyboardInteractiveAuthResponse::Success => {
                return Ok(ChallengeOutcome {
                    step: Step::Success,
                    asked,
                });
            }
            KeyboardInteractiveAuthResponse::Failure {
                remaining_methods,
                partial_success,
            } => {
                return Ok(ChallengeOutcome {
                    step: Step::Rejected {
                        remaining: remaining_methods,
                        partial: partial_success,
                    },
                    asked,
                });
            }
            KeyboardInteractiveAuthResponse::InfoRequest {
                name,
                instructions,
                prompts,
            } => (name, instructions, prompts),
        };
        if prompts.len() > MAX_PROMPT_FIELDS {
            return Err(ConnectError::Protocol {
                message: "server asked for too many values at once".to_owned(),
            });
        }
        let fields: Vec<AuthPromptField> = prompts
            .iter()
            .map(|p| AuthPromptField {
                label: clean_text(&p.prompt),
                echo: p.echo,
            })
            .collect();

        let answers = if fields.is_empty() {
            Vec::new() // Informational round; the protocol still wants a reply.
        } else {
            asked = true;
            match stored.take_if(|_| is_password_challenge(&fields)) {
                Some(password) => vec![password.expose_secret().to_owned()],
                // No one to ask: let the caller report a normal auth failure.
                None if hop.prompter.is_none() => {
                    return Ok(ChallengeOutcome {
                        step: Step::Rejected {
                            remaining: MethodSet::empty(),
                            partial: false,
                        },
                        asked,
                    });
                }
                None => hop
                    .ask(
                        AuthPromptKind::KeyboardInteractive,
                        clean_text(&name),
                        clean_text(&instructions),
                        fields,
                        attempt,
                    )
                    .await?
                    .iter()
                    .map(|s| s.expose_secret().to_owned())
                    .collect(),
            }
        };
        let sent = handle.authenticate_keyboard_interactive_respond(answers);
        response = answer(limit, sent).await?;
    }
    Err(ConnectError::Protocol {
        message: "server kept asking for more input".to_owned(),
    })
}

/// Why a private key can't be stored as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyProblem {
    /// The key is protected by a passphrase that was not given.
    NeedsPassphrase,
    /// The given passphrase doesn't open the key.
    WrongPassphrase,
    /// The file of a hardware security key, which only points to the key inside the hardware.
    SecurityKey,
    /// Not a private key in a supported format.
    Unreadable,
}

/// Check that a certificate is for signing in, and was made for this key.
///
/// # Errors
/// A sentence for the user; never any key material.
pub fn check_certificate(
    certificate: &str,
    private_key: &SecretString,
    passphrase: Option<&SecretString>,
) -> Result<(), &'static str> {
    let cert = Certificate::from_openssh(certificate.trim())
        .map_err(|_| "that is not an OpenSSH certificate")?;
    if !cert.cert_type().is_user() {
        return Err("that certificate is for a server, not for signing in");
    }
    let key = decode_key(private_key, passphrase)
        .map_err(|_| "the private key can't be opened: check it and its passphrase")?;
    if key.public_key().key_data() != cert.public_key() {
        return Err("that certificate belongs to another key");
    }
    Ok(())
}

/// Check that a private key can be used with this passphrase, or without one.
///
/// # Errors
/// Returns the [`KeyProblem`]; never any key material.
pub fn check_private_key(
    pem: &SecretString,
    passphrase: Option<&SecretString>,
) -> Result<(), KeyProblem> {
    // Its kind can be read without the passphrase.
    if PrivateKey::from_openssh(pem.expose_secret().trim()).is_ok_and(|key| {
        matches!(
            key.algorithm(),
            Algorithm::SkEd25519 | Algorithm::SkEcdsaSha2NistP256
        )
    }) {
        return Err(KeyProblem::SecurityKey);
    }
    let open = |with: Option<&SecretString>| {
        decode_secret_key(pem.expose_secret(), with.map(ExposeSecret::expose_secret))
    };
    match (open(passphrase), passphrase) {
        (Ok(_), _) => Ok(()),
        (Err(russh::keys::Error::KeyIsEncrypted), _) => Err(KeyProblem::NeedsPassphrase),
        (Err(_), Some(_)) if matches!(open(None), Err(russh::keys::Error::KeyIsEncrypted)) => {
            Err(KeyProblem::WrongPassphrase)
        }
        (Err(_), _) => Err(KeyProblem::Unreadable),
    }
}

fn decode_key(
    private_key: &SecretString,
    passphrase: Option<&SecretString>,
) -> Result<PrivateKey, ConnectError> {
    decode_secret_key(
        private_key.expose_secret(),
        passphrase.map(ExposeSecret::expose_secret),
    )
    .map_err(|_| ConnectError::InvalidKey {
        reason: "failed to decode private key",
    })
}

async fn select_hash_alg(
    handle: &mut Handle<ClientHandler>,
    alg: Algorithm,
    limit: Duration,
) -> Result<Option<HashAlg>, ConnectError> {
    if !matches!(alg, Algorithm::Rsa { .. }) {
        return Ok(None);
    }
    let best = answer(limit, handle.best_supported_rsa_hash())
        .await?
        .flatten();
    // Never downgrade RSA signatures to SHA-1.
    Ok(Some(match best {
        Some(HashAlg::Sha512) => HashAlg::Sha512,
        _ => HashAlg::Sha256,
    }))
}

type AnyAgent = AgentClient<Box<dyn AgentStream + Send + Unpin>>;

/// The given socket, or the one named by `SSH_AUTH_SOCK`.
#[cfg(unix)]
async fn connect_agent(socket: Option<&Path>) -> Option<AnyAgent> {
    let agent = match socket {
        Some(path) => AgentClient::connect_uds(path).await,
        None => AgentClient::connect_env().await,
    };
    agent.ok().map(AgentClient::dynamic)
}

/// The given pipe, or the one named by `SSH_AUTH_SOCK`, or the agent that comes with Windows,
/// or Pageant.
#[cfg(windows)]
async fn connect_agent(socket: Option<&Path>) -> Option<AnyAgent> {
    const WINDOWS_AGENT: &str = r"\\.\pipe\openssh-ssh-agent";
    // Opening a pipe retries for as long as it is busy.
    const LIMIT: Duration = Duration::from_secs(3);
    let named = socket.map(Path::to_path_buf).or_else(|| {
        std::env::var_os("SSH_AUTH_SOCK")
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
    });
    let pipe = named.unwrap_or_else(|| WINDOWS_AGENT.into());
    if let Ok(Ok(agent)) = tokio::time::timeout(LIMIT, AgentClient::connect_named_pipe(&pipe)).await
    {
        return Some(agent.dynamic());
    }
    AgentClient::connect_pageant()
        .await
        .ok()
        .map(AgentClient::dynamic)
}

/// Try every agent identity. `None` means the agent offered nothing usable.
async fn authenticate_with_agent(
    handle: &mut Handle<ClientHandler>,
    username: &str,
    config: &SshConfig,
) -> Result<Option<Step>, ConnectError> {
    let Some(mut agent) = connect_agent(config.agent_socket.as_deref()).await else {
        tracing::debug!("ssh agent unavailable");
        return Ok(None);
    };
    let Ok(identities) = agent.request_identities().await else {
        tracing::debug!("failed to list ssh agent identities");
        return Ok(None);
    };
    let limit = config.sign_in_timeout;
    let mut last = None;
    for (idx, identity) in identities.into_iter().enumerate() {
        let pk = identity.public_key().into_owned();
        let hash_alg = select_hash_alg(handle, pk.algorithm(), limit).await?;
        let signed = handle.authenticate_publickey_with(username, pk, hash_alg, &mut agent);
        let result = tokio::time::timeout(limit, signed)
            .await
            .map_err(|_| ConnectError::SignInTimeout)?;
        match result.map(Step::from) {
            Ok(Step::Success) => return Ok(Some(Step::Success)),
            // This key was accepted and another factor is required: stop offering keys.
            Ok(step @ Step::Rejected { partial: true, .. }) => return Ok(Some(step)),
            Ok(step) => last = Some(step),
            Err(e) => {
                // The transport task winds down just after the failed reply.
                tokio::time::sleep(Duration::from_millis(50)).await;
                if handle.is_closed() {
                    return Err(ConnectError::AgentKeysExhausted { tried: idx + 1 });
                }
                tracing::debug!(error = %e, "agent key attempt failed");
            }
        }
    }
    Ok(last)
}

async fn disconnect_all(handles: Vec<Handle<ClientHandler>>) {
    for hop in handles.into_iter().rev() {
        let goodbye = hop.disconnect(Disconnect::ByApplication, "", "en");
        let _ = tokio::time::timeout(Duration::from_secs(1), goodbye).await;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    struct Silent;

    impl russh::server::Handler for Silent {
        type Error = russh::Error;
    }

    /// russh may be too busy with this server to hear that it should hang up, so the line itself
    /// has to end. Here russh isn't even told.
    #[tokio::test]
    async fn giving_up_after_the_key_exchange_ends_the_line() {
        let key = russh::keys::PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let (host, port) = (Hostname::new("a.test").unwrap(), Port::new(22).unwrap());
        let trust = TrustSnapshot::from_vault(vec![core_domain::KnownHost {
            pattern: host.as_str().to_owned(),
            port,
            algorithm: "ssh-ed25519".to_owned(),
            public_key: russh::keys::PublicKeyBase64::public_key_base64(key.public_key()),
            marker: core_domain::KnownHostMarker::Trusted,
            added_at: core_domain::Timestamp(0),
            comment: None,
            server: None,
            newer: core_domain::Newer::default(),
        }]);
        let mut server = russh::server::Config::default();
        server.keys = vec![key];
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        let server = tokio::spawn(async move {
            let run = russh::server::run_stream(Arc::new(server), theirs, Silent).await;
            let _ = run.unwrap().await;
        });
        let (handler, rejection, ..) = ClientHandler::new(host, port, Arc::new(trust));
        let config = Arc::new(build_russh_config(&SshConfig::default()));
        let (handle, keep) = talk(config, ours, handler, &rejection).await.unwrap();
        assert!(!server.is_finished());
        drop(keep);
        tokio::time::timeout(Duration::from_secs(20), server)
            .await
            .expect("the line ended")
            .unwrap();
        drop(handle);
    }

    #[test]
    fn a_sign_in_that_hangs_isnt_taken_for_a_wrong_address() {
        let said = ConnectError::SignInTimeout.to_string();
        assert!(!said.contains("timed out"), "{said}");
        assert!(ConnectError::SignInTimeout.is_retryable());
    }

    #[test]
    fn only_the_hybrid_key_exchanges_are_quantum_safe() {
        let with = |kex: &str| NegotiatedInfo {
            strict_kex: true,
            open_to_terrapin: false,
            kex: kex.to_owned(),
            host_key_alg: "ssh-ed25519".to_owned(),
            cipher: String::new(),
            mac: String::new(),
            host_fingerprint: String::new(),
        };
        for kex in ["mlkem768x25519-sha256", "sntrup761x25519-sha512"] {
            assert!(with(kex).quantum_safe(), "{kex}");
        }
        for kex in ["curve25519-sha256", "ecdh-sha2-nistp256", ""] {
            assert!(!with(kex).quantum_safe(), "{kex}");
        }
    }

    #[test]
    fn a_deleted_credential_is_not_replaced_by_the_agent() {
        assert!(AuthMethod::of_host(Some(None)).is_empty());
        let agent = AuthMethod::of_host(None);
        assert!(matches!(
            agent[..],
            [AuthMethod::Credential(CredentialSecret::Agent)]
        ));
    }

    #[test]
    fn types_of_known_keys_come_first_and_none_is_added() {
        let before = build_preferred_algorithms();
        let mut after = before.clone();
        known_types_first(&mut after, &["ssh-rsa".to_owned()]);
        assert!(matches!(after.key[0], Algorithm::Rsa { hash: Some(_) }));
        assert_eq!(after.key.len(), before.key.len());
        assert!(after.key.iter().all(|a| before.key.contains(a)));
        known_types_first(&mut after, &["ssh-ed25519".to_owned()]);
        assert_eq!(after.key[0], Algorithm::Ed25519);
    }

    #[test]
    fn preferred_algorithms_exclude_sha1_rsa_and_keep_sha2_and_strict_kex() {
        let pref = build_preferred_algorithms();
        assert!(
            !pref
                .key
                .iter()
                .any(|a| matches!(a, Algorithm::Rsa { hash: None })),
            "SHA-1 ssh-rsa must be excluded"
        );
        assert!(pref.key.iter().any(|a| matches!(
            a,
            Algorithm::Rsa {
                hash: Some(HashAlg::Sha256)
            }
        )));
        assert!(pref.key.iter().any(|a| matches!(
            a,
            Algorithm::Rsa {
                hash: Some(HashAlg::Sha512)
            }
        )));
        assert!(
            pref.kex
                .iter()
                .any(|k| k.as_ref() == "kex-strict-c-v00@openssh.com"),
            "strict-kex must be enabled"
        );
    }

    #[test]
    fn a_certificate_must_belong_to_its_key() {
        use russh::keys::ssh_key::certificate::{Builder, CertType};
        let key = |name: &str| crate::generate_ed25519(name).unwrap().private_key;
        let (ours, other, ca) = (key("ours"), key("other"), key("ca"));
        let open = |k: &SecretString| decode_key(k, None).unwrap();
        let sign = |kind| {
            let mut b =
                Builder::new([7; 16], open(&ours).public_key(), 0, u64::from(u32::MAX)).unwrap();
            b.cert_type(kind).unwrap();
            b.valid_principal("tester").unwrap();
            b.sign(&open(&ca)).unwrap().to_openssh().unwrap()
        };
        let cert = sign(CertType::User);
        assert_eq!(check_certificate(&format!("{cert}\n"), &ours, None), Ok(()));
        let refused = |cert: &str, key| check_certificate(cert, key, None).unwrap_err();
        assert!(refused(&cert, &other).contains("another key"));
        assert!(refused(&sign(CertType::Host), &ours).contains("for a server"));
        assert!(refused("ssh-ed25519 AAAA", &ours).contains("not an OpenSSH"));

        // A saved credential with a certificate signs in with it.
        let auth = AuthMethod::from_credential(CredentialSecret::PrivateKey {
            private_key: ours,
            passphrase: None,
            certificate: Some(cert),
        });
        assert_eq!(auth.method_name(), "certificate");
    }

    #[test]
    fn secrets_never_appear_in_debug_or_error_display() {
        let pw_secret = "super-secret-password-9999";
        let key_secret = "-----BEGIN OPENSSH PRIVATE KEY-----SECRET-KEY-BODY";
        let pass_secret = "my-ultra-secret-passphrase";

        let methods = vec![
            AuthMethod::password(SecretString::from(pw_secret)),
            AuthMethod::private_key(
                SecretString::from(key_secret),
                Some(SecretString::from(pass_secret)),
            ),
            AuthMethod::certificate(
                SecretString::from(key_secret),
                Some(SecretString::from(pass_secret)),
                "ssh-ed25519-cert-v01@openssh.com AAAA".into(),
            ),
            AuthMethod::agent(),
        ];

        let target = ConnectTarget {
            host: Hostname::new("example.com").unwrap(),
            port: Port::SSH,
            username: Username::new("tester").unwrap(),
            auth: methods,
            jump_chain: vec![],
        };

        let target_dbg = format!("{target:?}");
        for secret in [pw_secret, key_secret, pass_secret] {
            assert!(
                !target_dbg.contains(secret),
                "leaked in target Debug: {target_dbg}"
            );
        }

        let errors: Vec<ConnectError> = vec![
            ConnectError::AuthFailed {
                methods_tried: vec!["password", "private_key", "certificate", "agent"],
            },
            ConnectError::InvalidKey {
                reason: "failed to decode private key",
            },
            ConnectError::Timeout,
            ConnectError::TooManyJumpHops { max: 8 },
            ConnectError::Transport {
                message: "connection refused".into(),
            },
        ];
        for err in &errors {
            let disp = format!("{err}");
            let dbg = format!("{err:?}");
            for secret in [pw_secret, key_secret, pass_secret] {
                assert!(!disp.contains(secret), "leaked in Display: {disp}");
                assert!(!dbg.contains(secret), "leaked in Debug: {dbg}");
            }
        }
    }
}
