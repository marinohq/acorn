//! SSH sessions, authentication, host-key verification policy, `known_hosts` parsing,
//! ProxyJump chaining, reconnect backoff, and PTY shell streaming.
//!
//! Pure core library: no UI or Tauri dependencies. Secrets are held in
//! [`secrecy::SecretString`] and never appear in `Debug`, `Display`, or `tracing` output.

pub mod agent;
mod announce;
pub mod error;
pub mod hostkey;
pub mod keygen;
pub mod known_hosts;
pub mod prompt;
mod prove;
mod proxy;
pub mod reconnect;
pub mod session;
pub mod shell;
pub mod tunnel;

#[cfg(unix)]
pub use agent::SshAgentServer;
pub use agent::{AgentKeyRing, SignConfirmFn};
pub use announce::{Announcement, ProvenUpdate};
pub use error::{ConnectError, HostKeyRejection, SshError};
pub use hostkey::{
    HostKeyDecision, PresentedCertAuthority, PresentedHostKey, TrustSnapshot, evaluate_host_key,
};
pub use keygen::{
    GeneratedKey, Installed, KeyError, generate_ed25519, install_public_key, public_key_line,
    shell_quote,
};
pub use known_hosts::{
    HostMatcher, HostPattern, ImportReport, KnownHostEntry, KnownHostsFile, ParseWarning,
    fingerprint_sha256, fingerprint_sha256_base64,
};
pub use prompt::{
    AuthPromptField, AuthPromptKind, AuthPromptRequest, AuthPrompter, PromptFuture, clean_text,
    is_misleading,
};
pub use prove::{ProofError, prove_key};
pub use reconnect::{ReconnectPolicy, reconnect_with, reconnect_with_sleeper};
pub use session::{
    AuthMethod, ConnectTarget, JumpHop, KeyProblem, NegotiatedInfo, Session, SshConfig,
    build_preferred_algorithms, check_certificate, check_private_key, connect, connect_interactive,
    connect_interactive_at,
};
pub use shell::{
    DEFAULT_SHELL_CHANNEL_CAPACITY, ExecOutput, PtyRequest, Shell, ShellEvent, ShellWriter,
};
pub use tunnel::{
    ActiveTunnel, TunnelStats, start_dynamic_socks5, start_local_forward, start_remote_forward,
};
