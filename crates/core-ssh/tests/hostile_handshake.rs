//! Attacks before the sign-in: by somebody on the line between Acorn and the real server, and by
//! a server that breaks off, falls silent or sends garbage.
//!
//! The password must not leave this computer in any of them. Random bytes have fixed seeds.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::borrow::Cow;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use core_domain::{Hostname, KnownHost, KnownHostMarker, Port, Timestamp, Username};
use core_ssh::{
    AuthMethod, ConnectError, ConnectTarget, JumpHop, Session, SshConfig, TrustSnapshot, connect,
};
use rand::rngs::StdRng;
use rand::{Rng, RngExt, SeedableRng};
use russh::keys::{Algorithm, PrivateKey};
use russh::server::{self, Auth, Msg};
use russh::{Channel, Preferred, cipher, kex};
use secrecy::SecretString;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio::time::timeout;

/// Far more than anything here takes, also on a busy computer.
const PATIENCE: Duration = Duration::from_secs(30);

const DISCONNECT: u8 = 1;
const IGNORE: u8 = 2;
const KEXINIT: u8 = 20;
const NEWKEYS: u8 = 21;
const KEX_REPLY: u8 = 31;

type Outcome = Result<Session, ConnectError>;

fn target(port: u16) -> ConnectTarget {
    ConnectTarget {
        host: Hostname::new("127.0.0.1").unwrap(),
        port: Port::new(port).unwrap(),
        username: Username::new("tester").unwrap(),
        auth: vec![AuthMethod::password(SecretString::from("x"))],
        jump_chain: vec![],
    }
}

async fn attempt(target: ConnectTarget, known: Vec<KnownHost>, limit: Duration) -> Outcome {
    let config = SshConfig {
        connect_timeout: limit,
        ..SshConfig::default()
    };
    let trust = TrustSnapshot::from_vault(known);
    timeout(PATIENCE, connect(&target, &trust, &config))
        .await
        .expect("connecting ends by itself")
}

/// A failure that isn't a crash which russh caught.
fn failed(outcome: Outcome, what: &str) -> ConnectError {
    let Err(error) = outcome else {
        panic!("signed in: {what}");
    };
    assert!(!error.to_string().contains("panic"), "{what}: {error}");
    error
}

// ---- Somebody on the line ----

/// One SSH packet that isn't encrypted yet, with its length in front.
struct Packet(Vec<u8>);

impl Packet {
    fn new(payload: &[u8]) -> Self {
        let pad = 8 - (5 + payload.len()) % 8 + 8;
        let len = u32::try_from(1 + payload.len() + pad).unwrap();
        let mut all = len.to_be_bytes().to_vec();
        all.push(u8::try_from(pad).unwrap());
        all.extend(payload);
        all.resize(all.len() + pad, 0);
        Self(all)
    }

    async fn read(from: &mut (impl AsyncRead + Unpin)) -> std::io::Result<Self> {
        let mut all = vec![0; 4];
        from.read_exact(&mut all).await?;
        let len = u32::from_be_bytes(all[..].try_into().unwrap());
        all.resize(4 + len as usize, 0);
        from.read_exact(&mut all[4..]).await?;
        Ok(Self(all))
    }

    fn kind(&self) -> u8 {
        self.0[5]
    }

    /// Where the payload is. What fills up the rest means nothing, and nobody checks it.
    fn payload(&self) -> std::ops::Range<usize> {
        5..self.0.len() - usize::from(self.0[4])
    }
}

/// The version line, with its end.
async fn read_line(from: &mut (impl AsyncRead + Unpin)) -> std::io::Result<Vec<u8>> {
    let mut line = Vec::new();
    while !line.ends_with(b"\n") {
        line.push(from.read_u8().await?);
    }
    Ok(line)
}

/// What the one on the line does to the way from the server to Acorn.
#[derive(Clone, Copy)]
enum Attack {
    Nothing,
    /// The line breaks after so many bytes.
    Cut(usize),
    /// One byte that matters is changed: the n-th.
    Change(usize),
    /// Terrapin (CVE-2023-48795): one message more before the encryption, and the first encrypted
    /// one removed. The counters agree again, so nobody should notice.
    Terrapin,
}

/// Carries a connection to the real server, and attacks it. The number of bytes that the server
/// sent before the encryption goes to `plain`, and of those that count to `counted`.
async fn on_the_line(
    acorn: TcpStream,
    server: TcpStream,
    attack: Attack,
    sizes: Arc<[AtomicUsize; 2]>,
) -> std::io::Result<()> {
    let (mut acorn_out, mut acorn_in) = acorn.into_split();
    let (mut server_out, mut server_in) = server.into_split();
    let (removed, may_go_on) = tokio::sync::oneshot::channel::<()>();
    let up = tokio::spawn(async move {
        let version = read_line(&mut acorn_out).await?;
        server_in.write_all(&version).await?;
        loop {
            let packet = Packet::read(&mut acorn_out).await?;
            server_in.write_all(&packet.0).await?;
            if packet.kind() == NEWKEYS {
                break;
            }
        }
        // So that the first encrypted message of the server comes alone.
        let _ = may_go_on.await;
        tokio::io::copy(&mut acorn_out, &mut server_in).await
    });

    let (mut plain, mut counted) = (0, 0);
    let mut first = true;
    loop {
        let (mut bytes, matters, last) = if first {
            let line = read_line(&mut server_out).await?;
            let matters = 0..line.len() - 2;
            (line, matters, false)
        } else {
            let packet = Packet::read(&mut server_out).await?;
            let last = packet.kind() == NEWKEYS;
            if last && matches!(attack, Attack::Terrapin) {
                let more = Packet::new(&[IGNORE, 0, 0, 0, 0]);
                acorn_in.write_all(&more.0).await?;
            }
            (packet.0.clone(), packet.payload(), last)
        };
        first = false;
        match attack {
            Attack::Cut(at) if at < plain + bytes.len() => {
                acorn_in.write_all(&bytes[..at - plain]).await?;
                // Nothing more in either direction.
                up.abort();
                return Ok(());
            }
            Attack::Change(nth) if (counted..counted + matters.len()).contains(&nth) => {
                bytes[matters.start + nth - counted] ^= 0x55;
            }
            _ => {}
        }
        plain += bytes.len();
        counted += matters.len();
        acorn_in.write_all(&bytes).await?;
        if last {
            break;
        }
    }
    sizes[0].store(plain, Ordering::SeqCst);
    sizes[1].store(counted, Ordering::SeqCst);
    if matches!(attack, Attack::Terrapin) {
        // Until Acorn says something, the server has nothing to say but its extensions.
        let mut extensions = [0; 4096];
        // Nothing at all if Acorn has hung up already, which is what the test wants to see.
        if server_out.read(&mut extensions).await? == 0 {
            return Ok(());
        }
    }
    let _ = removed.send(());
    tokio::io::copy(&mut server_out, &mut acorn_in).await?;
    Ok(())
}

/// Counts who tried to sign in.
struct Server(Arc<AtomicUsize>);

/// Proves its key, and then never answers a question: how to sign in, or for a channel.
struct Mute {
    lets_in: bool,
}

impl server::Handler for Mute {
    type Error = russh::Error;

    async fn auth_password(&mut self, _: &str, _: &str) -> Result<Auth, Self::Error> {
        if !self.lets_in {
            std::future::pending::<()>().await;
        }
        Ok(Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        _: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut server::Session,
    ) -> Result<(), Self::Error> {
        // Dropping it would be a refusal.
        std::mem::forget(reply);
        Ok(())
    }
}

async fn signing_in_to(server: Mute, sign_in_timeout: Duration) -> Outcome {
    let victim = Victim::new(Preferred::default());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = Arc::clone(&victim.config);
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let _ = server::run_stream(config, tcp, server).await.unwrap().await;
    });
    let config = SshConfig {
        sign_in_timeout,
        ..SshConfig::default()
    };
    let trust = TrustSnapshot::from_vault(vec![known(&victim.key, port)]);
    timeout(PATIENCE, connect(&target(port), &trust, &config))
        .await
        .expect("signing in ends by itself")
}

/// The limit for connecting ends with the key exchange, and nothing came after it.
#[tokio::test]
async fn a_server_that_never_answers_the_sign_in_is_left() {
    let mute = Mute { lets_in: false };
    let outcome = signing_in_to(mute, Duration::from_millis(300)).await;
    assert!(
        matches!(outcome, Err(ConnectError::SignInTimeout)),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn a_server_that_never_opens_a_channel_doesnt_hold_up_a_command() {
    let session = signing_in_to(Mute { lets_in: true }, PATIENCE)
        .await
        .unwrap();
    let command = session.exec_bounded("true", 100, Duration::from_millis(300));
    let outcome = timeout(PATIENCE, command).await;
    assert!(outcome.expect("the limit covers all of it").is_err());
}

impl server::Handler for Server {
    type Error = russh::Error;

    async fn auth_password(&mut self, _: &str, _: &str) -> Result<Auth, Self::Error> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(Auth::Accept)
    }

    /// As a jump host.
    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host: &str,
        port: u32,
        _: &str,
        _: u32,
        reply: server::ChannelOpenHandle,
        _: &mut server::Session,
    ) -> Result<(), Self::Error> {
        let to = (host.to_owned(), u16::try_from(port).unwrap());
        reply.accept().await;
        tokio::spawn(async move {
            let mut next = TcpStream::connect(to).await.unwrap();
            let _ = tokio::io::copy_bidirectional(&mut channel.into_stream(), &mut next).await;
        });
        Ok(())
    }
}

struct Victim {
    key: PrivateKey,
    config: Arc<server::Config>,
    sign_ins: Arc<AtomicUsize>,
    sizes: Arc<[AtomicUsize; 2]>,
}

impl Victim {
    fn new(preferred: Preferred) -> Self {
        let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let mut config = server::Config::default();
        config.keys = vec![key.clone()];
        config.preferred = preferred;
        Self {
            key,
            config: Arc::new(config),
            sign_ins: Arc::default(),
            sizes: Arc::default(),
        }
    }

    /// Its key is the trusted one, so the key alone doesn't stop the attack.
    async fn attacked(&self, attack: Attack, limit: Duration) -> Outcome {
        let real = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let line = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (to_server, to_line) = (real.local_addr().unwrap(), line.local_addr().unwrap());
        let (config, sign_ins) = (Arc::clone(&self.config), Arc::clone(&self.sign_ins));
        tokio::spawn(async move {
            let (tcp, _) = real.accept().await.unwrap();
            if let Ok(running) = server::run_stream(config, tcp, Server(sign_ins)).await {
                let _ = running.await;
            }
        });
        let sizes = Arc::clone(&self.sizes);
        tokio::spawn(async move {
            let (acorn, _) = line.accept().await.unwrap();
            let server = TcpStream::connect(to_server).await.unwrap();
            let _ = on_the_line(acorn, server, attack, sizes).await;
        });
        let known = vec![known(&self.key, to_line.port())];
        attempt(target(to_line.port()), known, limit).await
    }
}

fn known(key: &PrivateKey, port: u16) -> KnownHost {
    let public = key.public_key().to_openssh().unwrap();
    let mut words = public.split_whitespace();
    KnownHost {
        pattern: "127.0.0.1".into(),
        port: Port::new(port).unwrap(),
        algorithm: words.next().unwrap().into(),
        public_key: words.next().unwrap().into(),
        marker: KnownHostMarker::Trusted,
        added_at: Timestamp(1),
        comment: None,
        server: None,
        newer: core_domain::Newer::default(),
    }
}

/// OpenSSH CVE-2025-26465: an error in the middle of the key exchange skipped the check.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_line_that_breaks_anywhere_in_the_key_exchange_ends_before_the_sign_in() {
    let victim = Victim::new(Preferred::default());
    let whole = victim.attacked(Attack::Nothing, PATIENCE).await;
    assert!(whole.is_ok(), "without an attack it must work: {whole:?}");
    assert_eq!(victim.sign_ins.swap(0, Ordering::SeqCst), 1);

    let all = victim.sizes[0].load(Ordering::SeqCst);
    assert!(all > 500, "{all}");
    // The last bytes one by one: there the server has proven its key already.
    for at in (0..all - 20).step_by(41).chain(all - 20..all) {
        let error = failed(victim.attacked(Attack::Cut(at), PATIENCE).await, "cut");
        assert!(!matches!(error, ConnectError::Timeout), "hung at {at}");
    }
    assert_eq!(victim.sign_ins.load(Ordering::SeqCst), 0);
}

/// Everything that is said before the encryption is signed, from the version to the key.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_changed_byte_in_the_key_exchange_ends_it_before_the_sign_in() {
    let victim = Victim::new(Preferred::default());
    let whole = victim.attacked(Attack::Nothing, PATIENCE).await;
    assert!(whole.is_ok(), "without an attack it must work: {whole:?}");
    assert_eq!(victim.sign_ins.swap(0, Ordering::SeqCst), 1);

    let all = victim.sizes[1].load(Ordering::SeqCst);
    let victim = Arc::new(victim);
    let places: Vec<_> = (0..all).step_by(29).chain([all - 1]).collect();
    for some in places.chunks(8) {
        let mut attacks = JoinSet::new();
        for nth in some.iter().copied() {
            let victim = Arc::clone(&victim);
            attacks.spawn(async move {
                // Some changes only make Acorn wait for more, so the limit is short.
                let limit = Duration::from_secs(2);
                let outcome = victim.attacked(Attack::Change(nth), limit).await;
                failed(outcome, &format!("byte {nth} changed"));
            });
        }
        attacks.join_all().await;
    }
    assert_eq!(victim.sign_ins.load(Ordering::SeqCst), 0);
}

/// An older server, without the strict key exchange that OpenSSH 9.6 brought.
fn not_strict(ciphers: &'static [cipher::Name]) -> Preferred {
    let usual = Preferred::default();
    let strict = [
        kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT,
        kex::EXTENSION_OPENSSH_STRICT_KEX_AS_SERVER,
    ];
    let kex = usual.kex.iter().filter(|k| !strict.contains(k));
    Preferred {
        kex: Cow::Owned(kex.copied().collect()),
        cipher: Cow::Borrowed(ciphers),
        ..usual
    }
}

/// Without strict key exchange the attack works with ChaCha20-Poly1305, as it counts by the
/// number of the message. AES-GCM has a counter of its own, AES-CTR goes on where it was.
#[tokio::test]
async fn terrapin_is_noticed_wherever_the_server_offers_aes() {
    const WITH_GCM: &[cipher::Name] = &[
        cipher::CHACHA20_POLY1305,
        cipher::AES_256_GCM,
        cipher::AES_256_CTR,
    ];
    const WITH_CTR: &[cipher::Name] = &[cipher::CHACHA20_POLY1305, cipher::AES_256_CTR];
    for ciphers in [WITH_GCM, WITH_CTR] {
        let victim = Victim::new(not_strict(ciphers));
        let plain = victim.attacked(Attack::Nothing, PATIENCE).await.unwrap();
        let info = plain.negotiated_info().unwrap();
        assert!(!info.strict_kex && !info.open_to_terrapin);
        assert_eq!(victim.sign_ins.swap(0, Ordering::SeqCst), 1);
        // With AES-CTR the next length is garbage, so Acorn may wait for bytes that never come.
        let outcome = victim
            .attacked(Attack::Terrapin, Duration::from_secs(5))
            .await;
        failed(outcome, "a message was removed unnoticed");
        assert_eq!(victim.sign_ins.load(Ordering::SeqCst), 0);
    }
}

/// With strict key exchange the additional message alone ends it, whatever the cipher.
#[tokio::test]
async fn terrapin_fails_with_strict_key_exchange() {
    let victim = Victim::new(Preferred {
        cipher: Cow::Borrowed(&[cipher::CHACHA20_POLY1305]),
        ..Preferred::default()
    });
    let error = failed(victim.attacked(Attack::Terrapin, PATIENCE).await, "strict");
    assert!(error.to_string().contains("strict key exchange"), "{error}");
    assert_eq!(victim.sign_ins.load(Ordering::SeqCst), 0);
}

/// What is left, and that the attack above is a real one: an old server that offers nothing but
/// ChaCha20. Only its list of extensions can be removed. Acorn says that it isn't protected.
#[tokio::test]
async fn an_old_server_with_only_chacha20_is_reported_as_not_strict() {
    let victim = Victim::new(not_strict(&[cipher::CHACHA20_POLY1305]));
    let session = victim.attacked(Attack::Terrapin, PATIENCE).await.unwrap();
    let info = session.negotiated_info().unwrap();
    assert!(!info.strict_kex && info.open_to_terrapin);
}

// ---- A hostile server ----

/// Connects to a server that only does `play`. Returns also what Acorn sent to it, if it listened.
async fn against<F>(limit: Duration, play: impl FnOnce(TcpStream) -> F) -> (Outcome, Vec<u8>)
where
    F: Future<Output = std::io::Result<Vec<u8>>> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let accept = listener.accept();
    let connecting = attempt(target(port), vec![], limit);
    tokio::pin!(connecting);
    let server = tokio::select! {
        caller = accept => tokio::spawn(play(caller.unwrap().0)),
        outcome = &mut connecting => panic!("ended before it connected: {outcome:?}"),
    };
    let outcome = connecting.await;
    let heard = timeout(PATIENCE, server)
        .await
        .expect("Acorn hangs up when it gives up")
        .unwrap();
    (outcome, heard.unwrap_or_default())
}

/// Send all of it, then listen until the other side hangs up.
async fn send(mut tcp: TcpStream, bytes: Vec<u8>, close: bool) -> std::io::Result<Vec<u8>> {
    let (mut from, mut to) = tcp.split();
    let mut heard = Vec::new();
    let sending = async {
        let _ = to.write_all(&bytes).await;
        if close {
            let _ = to.shutdown().await;
        }
    };
    let (_, _) = tokio::join!(sending, from.read_to_end(&mut heard));
    Ok(heard)
}

fn random(seed: u64, len: usize) -> Vec<u8> {
    let mut bytes = vec![0; len];
    StdRng::seed_from_u64(seed).fill_bytes(&mut bytes);
    bytes
}

fn text(out: &mut Vec<u8>, text: &str) {
    out.extend(u32::try_from(text.len()).unwrap().to_be_bytes());
    out.extend(text.as_bytes());
}

const VERSION: &[u8] = b"SSH-2.0-Hostile\r\n";

/// An honest list of algorithms, or one with other names for the key exchange.
fn kexinit(exchange: &str) -> Packet {
    let mut all = vec![KEXINIT];
    all.extend([7; 16]);
    let (cipher, mac) = ("aes256-ctr", "hmac-sha2-256");
    let names = [
        exchange,
        "ssh-ed25519",
        cipher,
        cipher,
        mac,
        mac,
        "none",
        "none",
        "",
        "",
    ];
    for name in names {
        text(&mut all, name);
    }
    all.extend([0; 5]);
    Packet::new(&all)
}

/// The kinds of packets in what Acorn sent, up to where it turns on the encryption.
fn kinds(mut heard: &[u8]) -> Vec<u8> {
    let Some(end) = heard.iter().position(|b| *b == b'\n') else {
        return Vec::new();
    };
    heard = &heard[end + 1..];
    let mut kinds = Vec::new();
    while let Some((len, rest)) = heard.split_first_chunk() {
        let len = u32::from_be_bytes(*len) as usize;
        assert!(len <= rest.len(), "not a whole packet");
        kinds.push(rest[1]);
        heard = &rest[len..];
    }
    kinds
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn garbage_in_place_of_the_key_exchange_ends_it_before_the_sign_in() {
    for seed in 0..60 {
        let mut dice = StdRng::seed_from_u64(seed);
        let len = dice.random_range(1..5_000);
        let garbage = random(seed, len);
        // After the version, as a packet, and as an answer to the key exchange that Acorn began.
        let mut stages = vec![garbage.clone(), [VERSION, &garbage].concat()];
        let mut packet = Packet::new(&garbage);
        stages.push([VERSION, &packet.0].concat());
        stages.push([VERSION, &kexinit("curve25519-sha256").0, &packet.0].concat());
        for kind in [KEXINIT, KEX_REPLY] {
            packet.0[5] = kind;
            stages.push([VERSION, &packet.0].concat());
            stages.push([VERSION, &kexinit("curve25519-sha256").0, &packet.0].concat());
        }
        for (n, bytes) in stages.into_iter().enumerate() {
            let what = format!("seed {seed}, stage {n}");
            let (outcome, heard) = against(PATIENCE, |tcp| send(tcp, bytes, true)).await;
            let error = failed(outcome, &what);
            assert!(!matches!(error, ConnectError::Timeout), "{what} hung");
            let sent = kinds(&heard);
            assert!(!sent.contains(&NEWKEYS), "{what}: {sent:?}");
        }
    }
}

/// libssh CVE-2018-10933, the other way round: the server says "you are in" at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_message_takes_the_place_of_the_key_exchange() {
    for kind in 0..=255 {
        if kind == KEXINIT {
            continue;
        }
        for before in [None, Some(kexinit("curve25519-sha256"))] {
            let early = before.is_none();
            let mut bytes = VERSION.to_vec();
            bytes.extend(before.map(|p| p.0).unwrap_or_default());
            for _ in 0..3 {
                bytes.extend(Packet::new(&[kind, 0, 0, 0, 0]).0);
            }
            let (outcome, heard) = against(PATIENCE, |tcp| send(tcp, bytes, true)).await;
            failed(outcome, &format!("message {kind}, early: {early}"));
            let sent = kinds(&heard);
            assert!(!sent.contains(&NEWKEYS), "{kind}: {sent:?}");
        }
    }
}

/// Neither silence nor an endless flood keeps Acorn, or leaves something running behind.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_that_never_gets_to_the_point_is_left() {
    let limit = Duration::from_secs(2);
    let silent = [
        Vec::new(),
        b"SSH-2.0".to_vec(),
        VERSION.to_vec(),
        [VERSION, &kexinit("curve25519-sha256").0].concat(),
        // Says that 200,000 bytes follow.
        [VERSION, &[0, 3, 13, 64]].concat(),
    ];
    for (n, bytes) in silent.into_iter().enumerate() {
        let (outcome, _) = against(limit, |tcp| send(tcp, bytes, false)).await;
        let error = failed(outcome, "silent");
        assert!(matches!(error, ConnectError::Timeout), "stage {n}: {error}");
    }
    let floods = [
        (Vec::new(), b"no version yet\r\n".to_vec()),
        (Vec::new(), vec![b'x'; 100]),
        (VERSION.to_vec(), Packet::new(&[IGNORE, 0, 0, 0, 0]).0),
    ];
    for (start, again) in floods {
        let (outcome, _) = against(limit, |tcp| flood(tcp, start, again)).await;
        failed(outcome, "flood");
    }
}

/// The same with a jump host in between, whose connection is a good one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_behind_a_jump_host_that_never_gets_to_the_point_is_left() {
    for flooding in [false, true] {
        let jump = Victim::new(Preferred::default());
        let real = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let jump_port = real.local_addr().unwrap().port();
        let (config, sign_ins) = (Arc::clone(&jump.config), Arc::clone(&jump.sign_ins));
        let session = tokio::spawn(async move {
            let (tcp, _) = real.accept().await.unwrap();
            let running = server::run_stream(config, tcp, Server(sign_ins)).await;
            let _ = running.unwrap().await;
        });
        let hostile = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut target = target(hostile.local_addr().unwrap().port());
        target.jump_chain = vec![JumpHop {
            host: target.host.clone(),
            port: Port::new(jump_port).unwrap(),
            username: target.username.clone(),
            auth: target.auth.clone(),
        }];
        tokio::spawn(async move {
            let (tcp, _) = hostile.accept().await.unwrap();
            if flooding {
                let again = Packet::new(&[IGNORE, 0, 0, 0, 0]).0;
                flood(tcp, VERSION.to_vec(), again).await
            } else {
                send(tcp, VERSION.to_vec(), false).await
            }
        });
        let known = vec![known(&jump.key, jump_port)];
        let limit = Duration::from_secs(4);
        failed(attempt(target, known, limit).await, "behind a jump host");
        assert_eq!(jump.sign_ins.load(Ordering::SeqCst), 1);
        // The hostile server hears only from the jump host, so that is where to look.
        let left = timeout(PATIENCE, session).await;
        assert!(left.is_ok(), "still connected, flooding: {flooding}");
    }
}

/// Send the same again and again, until the other side hangs up.
async fn flood(tcp: TcpStream, start: Vec<u8>, again: Vec<u8>) -> std::io::Result<Vec<u8>> {
    async fn drain(mut from: impl AsyncRead + Unpin) {
        let _ = tokio::io::copy(&mut from, &mut tokio::io::sink()).await;
    }
    async fn pour(mut to: impl AsyncWrite + Unpin, start: Vec<u8>, again: Vec<u8>) {
        let much = again.repeat(64);
        if to.write_all(&start).await.is_ok() {
            while to.write_all(&much).await.is_ok() {}
        }
    }
    let (from, to) = tcp.into_split();
    tokio::join!(drain(from), pour(to, start, again));
    Ok(Vec::new())
}

/// What a server says of itself ends up in a message, and that may be printed in a terminal.
#[tokio::test]
async fn a_server_cannot_steer_the_terminal_through_an_error() {
    let evil = format!("\x1b]0;pwned\x07\u{202e}{}", "x".repeat(10_000));
    let goodbye = {
        let mut all = vec![DISCONNECT, 0, 0, 0, 2];
        text(&mut all, &evil);
        text(&mut all, "");
        Packet::new(&all)
    };
    for packet in [kexinit(&evil), goodbye] {
        let bytes = [VERSION, &packet.0].concat();
        let (outcome, _) = against(PATIENCE, |tcp| send(tcp, bytes, true)).await;
        let error = failed(outcome, "evil text").to_string();
        assert!(!error.contains(['\x1b', '\x07', '\u{202e}']), "{error:?}");
        assert!(error.len() < 5_000, "{} bytes", error.len());
    }
}
