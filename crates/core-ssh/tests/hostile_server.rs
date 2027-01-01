//! What a server can and can't do to this side of the connection. The server runs in this
//! process, so it can break rules that OpenSSH keeps.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use core_domain::{Hostname, KnownHost, KnownHostMarker, Port, Timestamp, Username};
use core_ssh::{
    AuthMethod, ConnectTarget, Session, SshConfig, TrustSnapshot, connect, start_dynamic_socks5,
    start_local_forward, start_remote_forward,
};
use russh::keys::{Algorithm, PrivateKey};
use russh::server::{self, Auth, Msg};
use russh::{Channel, ChannelId};
use secrecy::SecretString;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::time::timeout;

const PATIENCE: Duration = Duration::from_secs(5);

struct Server;

impl server::Handler for Server {
    type Error = russh::Error;

    async fn auth_password(&mut self, _: &str, _: &str) -> Result<Auth, Self::Error> {
        Ok(Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        _: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut server::Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    /// Prints forever.
    async fn exec_request(
        &mut self,
        channel: ChannelId,
        _: &[u8],
        session: &mut server::Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        let handle = session.handle();
        tokio::spawn(
            async move { while handle.data(channel, vec![b'x'; 32 * 1024]).await.is_ok() {} },
        );
        Ok(())
    }

    /// Whatever a forward asks for answers with an echo.
    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        _: &str,
        _: u32,
        _: &str,
        _: u32,
        reply: server::ChannelOpenHandle,
        _: &mut server::Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        tokio::spawn(async move {
            let (mut from, mut to) = tokio::io::split(channel.into_stream());
            let _ = tokio::io::copy(&mut from, &mut to).await;
        });
        Ok(())
    }

    async fn tcpip_forward(
        &mut self,
        _: &str,
        port: &mut u32,
        _: &mut server::Session,
    ) -> Result<bool, Self::Error> {
        // Any port will do, and this server always picks the same.
        if *port == 0 {
            *port = 8080;
        }
        Ok(true)
    }

    async fn cancel_tcpip_forward(
        &mut self,
        _: &str,
        _: u32,
        _: &mut server::Session,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

/// A connection to such a server, and the server's end of it.
async fn connected() -> (Session, server::Handle) {
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let public = key.public_key().to_openssh().unwrap();
    let mut words = public.split_whitespace();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = Port::new(listener.local_addr().unwrap().port()).unwrap();
    let known = KnownHost {
        pattern: "127.0.0.1".into(),
        port,
        algorithm: words.next().unwrap().into(),
        public_key: words.next().unwrap().into(),
        marker: KnownHostMarker::Trusted,
        added_at: Timestamp(1),
        comment: None,
        server: None,
        newer: core_domain::Newer::default(),
    };
    let (send, handle) = oneshot::channel();
    tokio::spawn(async move {
        let mut config = server::Config::default();
        config.keys = vec![key];
        let config = Arc::new(config);
        let (tcp, _) = listener.accept().await.unwrap();
        let running = server::run_stream(config, tcp, Server).await.unwrap();
        let _ = send.send(running.handle());
        let _ = running.await;
    });
    let target = ConnectTarget {
        host: Hostname::new("127.0.0.1").unwrap(),
        port,
        username: Username::new("tester").unwrap(),
        auth: vec![AuthMethod::password(SecretString::from("x"))],
        jump_chain: vec![],
    };
    let trust = TrustSnapshot::from_vault(vec![known]);
    let session = connect(&target, &trust, &SshConfig::default())
        .await
        .unwrap();
    (session, handle.await.unwrap())
}

/// Ends, one way or the other, within a moment.
async fn ends(stream: &mut TcpStream) -> bool {
    let mut rest = Vec::new();
    timeout(PATIENCE, stream.read_to_end(&mut rest))
        .await
        .is_ok()
}

async fn echoes(stream: &mut TcpStream) {
    stream.write_all(b"ping").await.unwrap();
    let mut back = [0; 4];
    timeout(PATIENCE, stream.read_exact(&mut back))
        .await
        .expect("an answer through the tunnel")
        .unwrap();
    assert_eq!(&back, b"ping");
}

#[tokio::test]
async fn a_server_cannot_open_what_nobody_asked_for() {
    let (session, server) = connected().await;
    assert!(server.channel_open_agent().await.is_err(), "agent");
    assert!(server.channel_open_x11("a", 1).await.is_err(), "x11");
    assert!(server.channel_open_session().await.is_err(), "session");
    assert!(
        server
            .channel_open_direct_tcpip("127.0.0.1", 22, "a", 1)
            .await
            .is_err(),
        "direct-tcpip"
    );
    assert!(
        server.channel_open_direct_streamlocal("/s").await.is_err(),
        "direct-streamlocal"
    );
    assert!(
        server
            .channel_open_forwarded_streamlocal("/s")
            .await
            .is_err(),
        "forwarded-streamlocal"
    );
    assert!(
        server
            .channel_open_forwarded_tcpip("127.0.0.1", 9, "a", 1)
            .await
            .is_err(),
        "a port that was never forwarded"
    );
    drop(session);
}

#[tokio::test]
async fn a_remote_forward_reaches_its_target_and_stops_with_the_tunnel() {
    let (session, server) = connected().await;
    let session = Arc::new(session);
    let local = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = local.local_addr().unwrap().port();
    let tunnel = start_remote_forward(
        Arc::clone(&session),
        "127.0.0.1",
        8080,
        "127.0.0.1".into(),
        port,
    )
    .await
    .unwrap();
    // The same port on another address would take over the connections of the first.
    let second = start_remote_forward(session, "0.0.0.0", 8080, "127.0.0.1".into(), 1).await;
    assert!(second.is_err());
    let opened = server
        .channel_open_forwarded_tcpip("127.0.0.1", 8080, "a", 1)
        .await
        .expect("a forwarded port is accepted");
    let mut remote = opened.into_stream();
    remote.write_all(b"ping").await.unwrap();
    let (mut target, _) = timeout(PATIENCE, local.accept()).await.unwrap().unwrap();
    let mut got = [0; 4];
    target.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"ping");

    tunnel.stop();
    assert!(ends(&mut target).await, "still connected after the stop");
}

/// A server can name a port that another tunnel has, and so lead its connections astray.
#[tokio::test]
async fn a_server_cannot_give_one_port_to_two_tunnels() {
    let (session, _server) = connected().await;
    let register = |port, target| {
        session.register_remote_forward("127.0.0.1", port, "127.0.0.1".into(), target)
    };
    assert_eq!(register(8080, 1).await.unwrap(), 8080);
    assert!(register(0, 2).await.is_err());
}

#[tokio::test]
async fn stopping_a_tunnel_ends_its_connections() {
    let (session, _server) = connected().await;
    let tunnel = start_local_forward(Arc::new(session), "127.0.0.1:0", "db".into(), 5432)
        .await
        .unwrap();
    let mut client = TcpStream::connect(tunnel.bound_addr().unwrap())
        .await
        .unwrap();
    echoes(&mut client).await;
    tunnel.stop();
    assert!(ends(&mut client).await, "still connected after the stop");
}

#[tokio::test]
async fn closing_a_session_ends_everything_that_uses_it() {
    let (session, _server) = connected().await;
    let session = Arc::new(session);
    let mut stream = session.open_direct_tcpip("db", 1, "a", 1).await.unwrap();
    session.close().await;
    let mut rest = Vec::new();
    let ended = timeout(PATIENCE, stream.read_to_end(&mut rest)).await;
    assert!(ended.is_ok(), "a channel outlived the session");
    assert!(session.exec("true").await.is_err());
}

#[tokio::test]
async fn a_command_that_never_stops_printing_is_given_up_on() {
    let (session, _server) = connected().await;
    let out = timeout(Duration::from_secs(20), session.exec("yes")).await;
    assert!(out.expect("exec has a limit").is_err());
}

/// What the proxy answers to these bytes, up to the point where it hangs up.
async fn socks(proxy: std::net::SocketAddr, request: &[u8]) -> Vec<u8> {
    let mut client = TcpStream::connect(proxy).await.unwrap();
    client.write_all(request).await.unwrap();
    let mut answer = Vec::new();
    timeout(PATIENCE, client.read_to_end(&mut answer))
        .await
        .expect("the proxy hangs up")
        .unwrap();
    answer
}

#[tokio::test]
async fn the_socks_proxy_connects_and_refuses_everything_else() {
    let (session, _server) = connected().await;
    let tunnel = start_dynamic_socks5(Arc::new(session), "127.0.0.1:0")
        .await
        .unwrap();
    let proxy = tunnel.bound_addr().unwrap();

    let ipv6 = [&[4][..], &[0; 15], &[1]].concat();
    for address in [&[1, 10, 0, 0, 1][..], &[3, 2, b'd', b'b'], &ipv6] {
        let mut client = TcpStream::connect(proxy).await.unwrap();
        let request = [&[5, 1, 0, 5, 1, 0], address, &[0, 80]].concat();
        client.write_all(&request).await.unwrap();
        let mut answer = [0; 12];
        client.read_exact(&mut answer).await.unwrap();
        assert_eq!(answer[..4], [5, 0, 5, 0]);
        echoes(&mut client).await;
    }

    assert!(socks(proxy, &[4, 1]).await.is_empty(), "SOCKS4");
    assert_eq!(socks(proxy, &[5, 1, 2]).await, [5, 0xff], "with a password");
    let listen = socks(proxy, &[5, 1, 0, 5, 2, 0, 1]).await;
    assert_eq!(listen[..4], [5, 0, 5, 7], "asking it to listen");
    let odd = socks(proxy, &[5, 1, 0, 5, 1, 0, 9]).await;
    assert_eq!(odd[..4], [5, 0, 5, 8], "an unknown kind of address");
}
