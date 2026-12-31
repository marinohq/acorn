//! Clean-room Rust Mosh (Mobile Shell) client (`MIT OR Apache-2.0`).
//!
//! Implements:
//! - SSH bootstrap (`mosh-server new` + `MOSH CONNECT` parser with zeroizing keys)
//! - RFC 7253 AES-128-OCB3 authenticated encryption (128-bit tag, 96-bit nonce)
//! - Mosh UDP datagram framing, MTU fragmentation/reassembly, and bounded zlib compression
//! - SSP (State Synchronization Protocol) protobuf wire codec
//! - A client that survives packet loss and network changes
//! - A predictive local echo engine (not connected to the client yet)

pub mod bootstrap;
pub mod client;
pub mod ocb3;
pub mod packet;
pub mod prediction;
pub mod ssp;
pub mod transport;

use thiserror::Error;

pub use bootstrap::{BootstrapOptions, MoshBootstrap, bootstrap_over_ssh, parse_mosh_connect};
pub use client::{MoshWriter, connect};
pub use ocb3::Aes128Ocb3;
pub use packet::{Direction, FragmentAssembler, Packet};
pub use prediction::PredictionEngine;
pub use ssp::{HostAction, MOSH_PROTOCOL_VERSION, TransportInstruction, UserAction};
pub use transport::Transport;

/// Errors produced by `core-mosh`. Messages never contain key material.
#[derive(Debug, Error)]
pub enum MoshError {
    #[error("ssh bootstrap error: {0}")]
    Ssh(#[from] core_ssh::SshError),
    #[error("failed to parse MOSH CONNECT line from server output")]
    BootstrapParse,
    #[error("packet authentication failed")]
    AuthFailed,
    #[error("invalid or truncated mosh packet")]
    InvalidPacket,
    #[error("zlib compression or decompression failed")]
    Compression,
    #[error("the server did not answer over UDP; a firewall may be blocking it")]
    NoReply,
    #[error("the session is closed")]
    Closed,
    #[error("udp io error: {0}")]
    Io(#[from] std::io::Error),
}
