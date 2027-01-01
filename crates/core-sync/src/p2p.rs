//! Zero-cloud Encrypted LAN P2P Pairing for Desktop <-> Mobile sync.
//!
//! Uses a 256-bit ephemeral pairing secret exchanged via QR code, derives a 6-digit
//! Short Authentication String (SAS) for human confirmation, and encrypts sync payloads
//! with XChaCha20-Poly1305 (`chacha20poly1305` + `hkdf`).
//!
//! Each direction has a key of its own, so nobody can send a device its own message back. Whoever
//! connects proves with a small first frame that they have the secret. Until then they get little
//! time and no memory, and a stranger doesn't end the pairing.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use secrecy::{ExposeSecret, SecretBox};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::SyncError;

/// Which of the two devices this is. It decides which key seals and which one opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    /// Shows the QR code and waits.
    Shows,
    /// Scanned it and connects.
    Scans,
}

impl Side {
    const fn other(self) -> Self {
        match self {
            Self::Shows => Self::Scans,
            Self::Scans => Self::Shows,
        }
    }
}

/// An ephemeral LAN pairing session (QR code payload + 6-digit SAS + AEAD channel).
pub struct PairingSession {
    secret: SecretBox<[u8; 32]>,
    sas_code: String,
    side: Side,
}

impl PairingSession {
    /// Generate a fresh random 256-bit LAN pairing session.
    ///
    /// # Errors
    /// Returns [`SyncError::Crypto`] if the system has no random bytes to give.
    pub fn generate() -> Result<Self, SyncError> {
        let mut raw = [0u8; 32];
        getrandom::fill(&mut raw).map_err(|_| SyncError::Crypto)?;
        Ok(Self::from_secret(raw, Side::Shows))
    }

    /// Reconstruct a pairing session from a scanned QR URI (`acorn-pair://v2/<host:port>/<b64>`).
    ///
    /// # Errors
    /// Returns [`SyncError::InvalidPairingUri`] if the URI is malformed or key length is wrong.
    pub fn from_qr_uri(uri: &str) -> Result<(String, Self), SyncError> {
        let rest = uri
            .strip_prefix("acorn-pair://v2/")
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
        Ok((addr.to_owned(), Self::from_secret(arr, Side::Scans)))
    }

    fn from_secret(raw: [u8; 32], side: Side) -> Self {
        let hk = Hkdf::<Sha256>::new(None, &raw);
        let mut sas_bytes = [0u8; 4];
        let _ = hk.expand(b"acorn/lan-pair/sas/v1", &mut sas_bytes);
        let sas_num = u32::from_be_bytes(sas_bytes) % 1_000_000;
        let sas_code = format!("{sas_num:06}");
        Self {
            secret: SecretBox::new(Box::new(raw)),
            sas_code,
            side,
        }
    }

    /// Format a QR-code URI for a peer on the local LAN (`acorn-pair://v2/<addr>/<key>`).
    #[must_use]
    pub fn to_qr_uri(&self, listen_addr: &str) -> String {
        let b64 =
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(self.secret.expose_secret());
        format!("acorn-pair://v2/{listen_addr}/{b64}")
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
        let key = self.derive_aead_key(self.side);
        let cipher = XChaCha20Poly1305::new((&*key).into());
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce).map_err(|_| SyncError::Crypto)?;
        let ct = cipher
            .encrypt(&XNonce::from(nonce), plaintext)
            .map_err(|_| SyncError::Crypto)?;
        let mut frame = Vec::with_capacity(24 + ct.len());
        frame.extend_from_slice(&nonce);
        frame.extend_from_slice(&ct);
        Ok(frame)
    }

    /// Decrypt and authenticate an incoming LAN sync payload frame.
    ///
    /// # Errors
    /// Returns [`SyncError::Crypto`] if the frame is truncated, tampered, or this device's own.
    pub fn open_frame(&self, frame: &[u8]) -> Result<Vec<u8>, SyncError> {
        if frame.len() < 24 + 16 {
            return Err(SyncError::Crypto);
        }
        let key = self.derive_aead_key(self.side.other());
        let cipher = XChaCha20Poly1305::new((&*key).into());
        let (nonce, ct) = frame.split_first_chunk::<24>().ok_or(SyncError::Crypto)?;
        cipher
            .decrypt(&XNonce::from(*nonce), ct)
            .map_err(|_| SyncError::Crypto)
    }

    /// The key for what `sender` seals.
    fn derive_aead_key(&self, sender: Side) -> Zeroizing<[u8; 32]> {
        let hk = Hkdf::<Sha256>::new(None, self.secret.expose_secret());
        let info: &[u8] = match sender {
            Side::Shows => b"acorn/lan-pair/aead/v2/shows",
            Side::Scans => b"acorn/lan-pair/aead/v2/scans",
        };
        let mut key = Zeroizing::new([0u8; 32]);
        let _ = hk.expand(info, &mut *key);
        key
    }
}

/// Maximum encrypted LAN P2P sync frame size (16 MiB).
pub const MAX_P2P_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// The first frame: nothing but the proof that the sender has the secret.
const HELLO_BYTES: usize = 24 + 16;
/// How long somebody who connected may take for that proof.
const HELLO_TIME: Duration = Duration::from_secs(2);

/// A connection that ends at a fixed time. A limit for each read alone would let somebody who
/// sends one byte now and then hold it for ever.
struct Until {
    stream: TcpStream,
    end: Instant,
}

impl Until {
    fn left(&self) -> std::io::Result<Option<Duration>> {
        match self.end.checked_duration_since(Instant::now()) {
            Some(left) if !left.is_zero() => Ok(Some(left)),
            _ => Err(std::io::ErrorKind::TimedOut.into()),
        }
    }
}

impl Read for Until {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.stream.set_read_timeout(self.left()?)?;
        self.stream.read(buf)
    }
}

impl Write for Until {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.stream.set_write_timeout(self.left()?)?;
        self.stream.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.stream.flush()
    }
}

/// Write one frame with its length in front.
fn send_frame(
    to: &mut impl Write,
    session: &PairingSession,
    plaintext: &[u8],
) -> Result<(), SyncError> {
    let sealed = session.seal_frame(plaintext)?;
    if sealed.len() > MAX_P2P_FRAME_BYTES {
        return Err(SyncError::Crypto);
    }
    let len = u32::try_from(sealed.len()).map_err(|_| SyncError::Crypto)?;
    to.write_all(&len.to_be_bytes())?;
    to.write_all(&sealed)?;
    to.flush()?;
    Ok(())
}

/// Read one frame of at most `most` bytes, and check who sealed it.
fn recv_frame(
    from: &mut impl Read,
    session: &PairingSession,
    most: usize,
) -> Result<Vec<u8>, SyncError> {
    let mut len_buf = [0u8; 4];
    from.read_exact(&mut len_buf)?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if !(HELLO_BYTES..=most).contains(&len) {
        return Err(SyncError::Crypto);
    }
    let mut sealed = vec![0u8; len];
    from.read_exact(&mut sealed)?;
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

    /// Wait up to `wait` for the paired device, receive its encrypted vault snapshot, and send ours
    /// back within `io_timeout`. Anybody else who connects is sent away, and the wait goes on.
    ///
    /// # Errors
    /// Returns [`SyncError::Io`] if no exchange with the paired device was finished in time.
    pub fn exchange_once(
        &self,
        session: &PairingSession,
        outgoing_payload: &[u8],
        wait: Duration,
        io_timeout: Duration,
    ) -> Result<Vec<u8>, SyncError> {
        let end = Instant::now() + wait;
        self.listener.set_nonblocking(true)?;
        loop {
            let now = Instant::now();
            if now >= end {
                return Err(SyncError::Io(std::io::ErrorKind::TimedOut.into()));
            }
            // Any failure to accept, such as somebody who hung up at once, is theirs and not ours.
            let Ok((stream, _)) = self.listener.accept() else {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            };
            stream.set_nonblocking(false)?;
            let mut peer = Until {
                stream,
                end: end.min(now + HELLO_TIME),
            };
            if recv_frame(&mut peer, session, HELLO_BYTES).is_err() {
                continue;
            }
            peer.end = Instant::now() + io_timeout;
            // A connection that breaks here may be tried again: a recorded first frame, sent by a
            // stranger, must not end the pairing either.
            let exchange =
                recv_frame(&mut peer, session, MAX_P2P_FRAME_BYTES).and_then(|incoming| {
                    send_frame(&mut peer, session, outgoing_payload).map(|()| incoming)
                });
            if let Ok(incoming) = exchange {
                return Ok(incoming);
            }
        }
    }
}

/// Connect to a listening peer using a scanned QR URI (`acorn-pair://v2/...`),
/// exchange encrypted vault snapshots, and return `(sas_code, peer_payload)`. All of it has to be
/// done within `io_timeout`.
///
/// # Errors
/// Returns [`SyncError`] on invalid URI, connection failure, or AEAD failure.
pub fn p2p_exchange_with_qr(
    qr_uri: &str,
    outgoing_payload: &[u8],
    io_timeout: Duration,
) -> Result<(String, Vec<u8>), SyncError> {
    let (addr, session) = PairingSession::from_qr_uri(qr_uri)?;
    // An address, never a name: a QR code must not make this device ask a name server.
    let addr: SocketAddr = addr.parse().map_err(|_| SyncError::InvalidPairingUri)?;
    let end = Instant::now() + io_timeout;
    let stream = TcpStream::connect_timeout(&addr, io_timeout)?;
    let mut peer = Until { stream, end };
    send_frame(&mut peer, &session, b"")?;
    send_frame(&mut peer, &session, outgoing_payload)?;
    let incoming = recv_frame(&mut peer, &session, MAX_P2P_FRAME_BYTES)?;
    Ok((session.sas_code().to_owned(), incoming))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOON: Duration = Duration::from_secs(5);

    /// The expected values come from Python (RFC 5869): both devices have to derive the same.
    #[test]
    fn derived_values_never_change() {
        let session = PairingSession::from_secret([7; 32], Side::Shows);
        assert_eq!(session.sas_code(), "455214");
        let key = |side| {
            let bytes = session.derive_aead_key(side);
            bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };
        assert_eq!(
            key(Side::Shows),
            "35d7c2bc6106e5bb8caf4a67e909442b3b78c86b97205034ea78d232baeb4bd1"
        );
        assert_eq!(
            key(Side::Scans),
            "df2d5a1ed4136c9cf887832da94a99de9e9f3d332f2c0968f84f9754b0d05abb"
        );
    }

    #[test]
    fn qr_pairing_round_trip_and_sas_match() {
        let desktop = PairingSession::generate().unwrap();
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
        let desktop = PairingSession::generate().unwrap();
        let listener = P2pSyncListener::bind("127.0.0.1:0").expect("bind p2p");
        let qr = desktop.to_qr_uri(&listener.local_addr().to_string());
        let expected_sas = desktop.sas_code().to_owned();

        let server_thread = std::thread::spawn(move || {
            listener
                .exchange_once(&desktop, b"desktop-encrypted-vault", SOON, SOON)
                .expect("server exchange")
        });

        let (sas, from_desktop) =
            p2p_exchange_with_qr(&qr, b"mobile-encrypted-vault", SOON).expect("client exchange");
        let from_mobile = server_thread.join().expect("join server");

        assert_eq!(sas, expected_sas);
        assert_eq!(from_desktop, b"desktop-encrypted-vault");
        assert_eq!(from_mobile, b"mobile-encrypted-vault");
    }

    #[test]
    fn nobody_can_send_a_device_its_own_message_back() {
        let desktop = PairingSession::generate().unwrap();
        let (_, mobile) = PairingSession::from_qr_uri(&desktop.to_qr_uri("127.0.0.1:1")).unwrap();
        for device in [&desktop, &mobile] {
            let frame = device.seal_frame(b"mine").unwrap();
            assert!(device.open_frame(&frame).is_err());
        }
    }

    #[test]
    fn strangers_dont_end_the_pairing() {
        let desktop = PairingSession::generate().unwrap();
        let listener = P2pSyncListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr();
        let qr = desktop.to_qr_uri(&addr.to_string());
        let waiting = std::thread::spawn(move || {
            listener.exchange_once(&desktop, b"desktop", Duration::from_secs(20), SOON)
        });

        // One hangs up, one talks nonsense, one announces 16 MB, one has another secret.
        drop(TcpStream::connect(addr).unwrap());
        let mut web = TcpStream::connect(addr).unwrap();
        web.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
        let mut big = TcpStream::connect(addr).unwrap();
        big.write_all(&16_000_000u32.to_be_bytes()).unwrap();
        let other = PairingSession::generate()
            .unwrap()
            .to_qr_uri(&addr.to_string());
        assert!(p2p_exchange_with_qr(&other, b"stranger", SOON).is_err());
        // And one says nothing at all.
        let _silent = TcpStream::connect(addr).unwrap();

        let (_, got) = p2p_exchange_with_qr(&qr, b"mobile", Duration::from_secs(10)).unwrap();
        assert_eq!(got, b"desktop");
        assert_eq!(waiting.join().unwrap().unwrap(), b"mobile");
    }

    /// One byte at a time keeps every single read short, but not the whole.
    #[test]
    fn a_slow_talker_runs_out_of_time() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut talker = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        let talking = std::thread::spawn(move || {
            while talker.write_all(&[0]).is_ok() {
                std::thread::sleep(Duration::from_millis(30));
            }
        });
        let start = Instant::now();
        let mut peer = Until {
            stream,
            end: start + Duration::from_millis(300),
        };
        assert!(peer.read_exact(&mut [0; 4096]).is_err());
        assert!(start.elapsed() < Duration::from_secs(3));
        drop(peer);
        talking.join().unwrap();
    }

    #[test]
    fn waiting_for_nobody_ends() {
        let listener = P2pSyncListener::bind("127.0.0.1:0").unwrap();
        let session = PairingSession::generate().unwrap();
        let wait = Duration::from_millis(100);
        assert!(listener.exchange_once(&session, b"", wait, SOON).is_err());
    }

    #[test]
    fn a_code_with_a_name_or_of_the_old_kind_is_refused() {
        let session = PairingSession::generate().unwrap();
        let named = session.to_qr_uri("nas.example.com:22");
        let old = session.to_qr_uri("127.0.0.1:1").replace("/v2/", "/v1/");
        for uri in [named, old] {
            assert!(matches!(
                p2p_exchange_with_qr(&uri, b"", SOON),
                Err(SyncError::InvalidPairingUri)
            ));
        }
    }
}
