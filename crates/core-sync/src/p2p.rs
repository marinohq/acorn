//! Zero-cloud Encrypted LAN P2P Pairing for Desktop <-> Mobile sync.
//!
//! Uses a 256-bit ephemeral pairing secret exchanged via QR code, derives a 6-digit
//! Short Authentication String (SAS) for human confirmation, and encrypts sync payloads
//! with XChaCha20-Poly1305 (`chacha20poly1305` + `hkdf`).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use rand::RngCore;
use secrecy::{ExposeSecret, SecretBox};
use sha2::Sha256;

use crate::SyncError;

/// An ephemeral LAN pairing session (QR code payload + 6-digit SAS + AEAD channel).
pub struct PairingSession {
    secret: SecretBox<[u8; 32]>,
    sas_code: String,
}

impl PairingSession {
    /// Generate a fresh random 256-bit LAN pairing session.
    #[must_use]
    pub fn generate() -> Self {
        let mut raw = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut raw);
        Self::from_secret(raw)
    }

    /// Reconstruct a pairing session from a scanned QR URI (`acorn-pair://v1/<host:port>/<b64>`).
    ///
    /// # Errors
    /// Returns [`SyncError::InvalidPairingUri`] if the URI is malformed or key length is wrong.
    pub fn from_qr_uri(uri: &str) -> Result<(String, Self), SyncError> {
        let rest = uri
            .strip_prefix("acorn-pair://v1/")
            .ok_or(SyncError::InvalidPairingUri)?;
        let (addr, key_b64) = rest.split_once('/').ok_or(SyncError::InvalidPairingUri)?;
        if addr.is_empty() {
            return Err(SyncError::InvalidPairingUri);
        }
        let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(key_b64)
            .map_err(|_| SyncError::InvalidPairingUri)?;
        let arr: [u8; 32] = decoded
            .try_into()
            .map_err(|_| SyncError::InvalidPairingUri)?;
        Ok((addr.to_owned(), Self::from_secret(arr)))
    }

    fn from_secret(raw: [u8; 32]) -> Self {
        let hk = Hkdf::<Sha256>::new(None, &raw);
        let mut sas_bytes = [0u8; 4];
        let _ = hk.expand(b"acorn/lan-pair/sas/v1", &mut sas_bytes);
        let sas_num = u32::from_be_bytes(sas_bytes) % 1_000_000;
        let sas_code = format!("{sas_num:06}");
        Self {
            secret: SecretBox::new(Box::new(raw)),
            sas_code,
        }
    }

    /// Format a QR-code URI for a peer on the local LAN (`acorn-pair://v1/<addr>/<key>`).
    #[must_use]
    pub fn to_qr_uri(&self, listen_addr: &str) -> String {
        let b64 =
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(self.secret.expose_secret());
        format!("acorn-pair://v1/{listen_addr}/{b64}")
    }

    /// 6-digit Short Authentication String for visual verification between devices.
    #[must_use]
    pub fn sas_code(&self) -> &str {
        &self.sas_code
    }

    /// Encrypt a LAN sync payload frame (`nonce(24) || ciphertext_and_tag`).
    ///
    /// # Errors
    /// Returns [`SyncError::Crypto`] on AEAD failure.
    pub fn seal_frame(&self, plaintext: &[u8]) -> Result<Vec<u8>, SyncError> {
        let key = self.derive_aead_key();
        let cipher = XChaCha20Poly1305::new((&key).into());
        let mut nonce = [0u8; 24];
        rand::rngs::OsRng.fill_bytes(&mut nonce);
        let ct = cipher
            .encrypt(XNonce::from_slice(&nonce), plaintext)
            .map_err(|_| SyncError::Crypto)?;
        let mut frame = Vec::with_capacity(24 + ct.len());
        frame.extend_from_slice(&nonce);
        frame.extend_from_slice(&ct);
        Ok(frame)
    }

    /// Decrypt and authenticate an incoming LAN sync payload frame.
    ///
    /// # Errors
    /// Returns [`SyncError::Crypto`] if the frame is truncated or tampered.
    pub fn open_frame(&self, frame: &[u8]) -> Result<Vec<u8>, SyncError> {
        if frame.len() < 24 + 16 {
            return Err(SyncError::Crypto);
        }
        let key = self.derive_aead_key();
        let cipher = XChaCha20Poly1305::new((&key).into());
        let (nonce, ct) = frame.split_at(24);
        cipher
            .decrypt(XNonce::from_slice(nonce), ct)
            .map_err(|_| SyncError::Crypto)
    }

    fn derive_aead_key(&self) -> [u8; 32] {
        let hk = Hkdf::<Sha256>::new(None, self.secret.expose_secret());
        let mut key = [0u8; 32];
        let _ = hk.expand(b"acorn/lan-pair/aead/v1", &mut key);
        key
    }
}

/// Maximum encrypted LAN P2P sync frame size (16 MiB).
pub const MAX_P2P_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Write a single length-prefixed XChaCha20-Poly1305 encrypted frame to a TCP stream.
///
/// # Errors
/// Returns [`SyncError`] on encryption failure, oversized payload, or I/O error.
pub fn p2p_send_frame(
    stream: &mut TcpStream,
    session: &PairingSession,
    plaintext: &[u8],
) -> Result<(), SyncError> {
    let sealed = session.seal_frame(plaintext)?;
    if sealed.len() > MAX_P2P_FRAME_BYTES {
        return Err(SyncError::Crypto);
    }
    let len = u32::try_from(sealed.len()).map_err(|_| SyncError::Crypto)?;
    stream.write_all(&len.to_be_bytes())?;
    stream.write_all(&sealed)?;
    stream.flush()?;
    Ok(())
}

/// Read and authenticate a single length-prefixed XChaCha20-Poly1305 frame from a TCP stream.
///
/// # Errors
/// Returns [`SyncError`] on I/O failure, oversized frame, or AEAD authentication failure.
pub fn p2p_recv_frame(
    stream: &mut TcpStream,
    session: &PairingSession,
) -> Result<Vec<u8>, SyncError> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf)?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if !(40..=MAX_P2P_FRAME_BYTES).contains(&len) {
        return Err(SyncError::Crypto);
    }
    let mut sealed = vec![0u8; len];
    stream.read_exact(&mut sealed)?;
    session.open_frame(&sealed)
}

/// One-shot LAN P2P listener for paired device vault exchange.
pub struct P2pSyncListener {
    listener: TcpListener,
    addr: SocketAddr,
}

impl P2pSyncListener {
    /// Bind an ephemeral or explicit LAN TCP port.
    ///
    /// # Errors
    /// Returns [`SyncError::Io`] if binding fails.
    pub fn bind(bind_addr: &str) -> Result<Self, SyncError> {
        let listener = TcpListener::bind(bind_addr)?;
        let addr = listener.local_addr()?;
        Ok(Self { listener, addr })
    }

    /// Local bound socket address (pass to [`PairingSession::to_qr_uri`]).
    #[must_use]
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Accept one peer connection, receive their encrypted vault snapshot, and send ours back.
    ///
    /// # Errors
    /// Returns [`SyncError`] on I/O or AEAD authentication failure.
    pub fn exchange_once(
        &self,
        session: &PairingSession,
        outgoing_payload: &[u8],
        io_timeout: Duration,
    ) -> Result<Vec<u8>, SyncError> {
        let (mut stream, _) = self.listener.accept()?;
        stream.set_read_timeout(Some(io_timeout))?;
        stream.set_write_timeout(Some(io_timeout))?;
        let incoming = p2p_recv_frame(&mut stream, session)?;
        p2p_send_frame(&mut stream, session, outgoing_payload)?;
        Ok(incoming)
    }
}

/// Connect to a listening peer using a scanned QR URI (`acorn-pair://v1/...`),
/// exchange encrypted vault snapshots, and return `(sas_code, peer_payload)`.
///
/// # Errors
/// Returns [`SyncError`] on invalid URI, connection failure, or AEAD failure.
pub fn p2p_exchange_with_qr(
    qr_uri: &str,
    outgoing_payload: &[u8],
    io_timeout: Duration,
) -> Result<(String, Vec<u8>), SyncError> {
    let (addr, session) = PairingSession::from_qr_uri(qr_uri)?;
    let mut stream = TcpStream::connect(&addr)?;
    stream.set_read_timeout(Some(io_timeout))?;
    stream.set_write_timeout(Some(io_timeout))?;
    p2p_send_frame(&mut stream, &session, outgoing_payload)?;
    let incoming = p2p_recv_frame(&mut stream, &session)?;
    Ok((session.sas_code().to_owned(), incoming))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_pairing_round_trip_and_sas_match() {
        let desktop = PairingSession::generate();
        let uri = desktop.to_qr_uri("192.168.1.42:49201");

        let (addr, mobile) = PairingSession::from_qr_uri(&uri).unwrap();
        assert_eq!(addr, "192.168.1.42:49201");
        assert_eq!(desktop.sas_code(), mobile.sas_code());
        assert_eq!(desktop.sas_code().len(), 6);

        let frame = desktop.seal_frame(b"encrypted-vault-delta").unwrap();
        assert_eq!(mobile.open_frame(&frame).unwrap(), b"encrypted-vault-delta");

        let mut bad = frame;
        bad[30] ^= 0xff;
        assert!(mobile.open_frame(&bad).is_err());
    }

    #[test]
    fn loopback_tcp_p2p_exchange_authenticates_both_directions() {
        let desktop = PairingSession::generate();
        let listener = P2pSyncListener::bind("127.0.0.1:0").expect("bind p2p");
        let qr = desktop.to_qr_uri(&listener.local_addr().to_string());
        let expected_sas = desktop.sas_code().to_owned();

        let server_thread = std::thread::spawn(move || {
            listener
                .exchange_once(&desktop, b"desktop-encrypted-vault", Duration::from_secs(5))
                .expect("server exchange")
        });

        let (sas, from_desktop) =
            p2p_exchange_with_qr(&qr, b"mobile-encrypted-vault", Duration::from_secs(5))
                .expect("client exchange");
        let from_mobile = server_thread.join().expect("join server");

        assert_eq!(sas, expected_sas);
        assert_eq!(from_desktop, b"desktop-encrypted-vault");
        assert_eq!(from_mobile, b"mobile-encrypted-vault");
    }
}
