//! A running Mosh session over UDP. It offers the same events as an SSH shell.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use core_ssh::ShellEvent;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::time::{sleep_until, timeout};

use crate::MoshError;
use crate::bootstrap::MoshBootstrap;
use crate::transport::Transport;

/// UDP is often blocked. Find out quickly, so the caller can use plain SSH instead.
const FIRST_REPLY: Duration = Duration::from_secs(4);
/// After this much silence, try from a new local port: the network may have changed.
const QUIET: Duration = Duration::from_secs(6);
const CLOSE_GRACE: Duration = Duration::from_millis(500);

enum Command {
    Keys(Vec<u8>),
    Resize(u16, u16),
    Close,
}

/// Sends input to a running session.
#[derive(Clone)]
pub struct MoshWriter(mpsc::Sender<Command>);

impl MoshWriter {
    /// # Errors
    /// [`MoshError::Closed`] if the session is over.
    pub async fn write(&self, data: &[u8]) -> Result<(), MoshError> {
        self.send(Command::Keys(data.to_vec())).await
    }

    /// # Errors
    /// [`MoshError::Closed`] if the session is over.
    pub async fn resize(&self, cols: u32, rows: u32) -> Result<(), MoshError> {
        self.send(Command::Resize(clamp(cols), clamp(rows))).await
    }

    /// # Errors
    /// [`MoshError::Closed`] if the session is already over.
    pub async fn close(&self) -> Result<(), MoshError> {
        self.send(Command::Close).await
    }

    async fn send(&self, command: Command) -> Result<(), MoshError> {
        self.0.send(command).await.map_err(|_| MoshError::Closed)
    }
}

fn clamp(n: u32) -> u16 {
    n.clamp(1, 2000) as u16
}

/// Connect to a `mosh-server` that was started over SSH.
///
/// # Errors
/// [`MoshError::NoReply`] if nothing answers, typically because a firewall blocks UDP.
pub async fn connect(
    server: SocketAddr,
    bootstrap: &MoshBootstrap,
    cols: u32,
    rows: u32,
) -> Result<(MoshWriter, mpsc::Receiver<ShellEvent>), MoshError> {
    let mut transport = Transport::new(bootstrap, clamp(cols), clamp(rows), Instant::now());
    let socket = bind(server).await?;
    let (events_tx, events) = mpsc::channel(64);
    let (commands_tx, commands) = mpsc::channel(64);

    let first = timeout(FIRST_REPLY, async {
        let mut buf = vec![0; 64 * 1024];
        loop {
            for datagram in transport.poll(Instant::now())? {
                let _ = socket.send(&datagram).await;
            }
            let wake = transport.next_wake(Instant::now());
            tokio::select! {
                got = socket.recv(&mut buf) => match got {
                    Ok(n) => {
                        if let Ok(r) = transport.receive(&buf[..n], Instant::now()) {
                            return Ok::<_, MoshError>(r.output);
                        }
                    }
                    // "Connection refused" can be the server still starting up.
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                },
                () = sleep_until(wake.into()) => {}
            }
        }
    })
    .await
    .map_err(|_| MoshError::NoReply)??;
    if !first.is_empty() {
        let _ = events_tx.send(ShellEvent::Data(first)).await;
    }
    tokio::spawn(run(transport, socket, server, commands, events_tx));
    Ok((MoshWriter(commands_tx), events))
}

async fn bind(server: SocketAddr) -> std::io::Result<UdpSocket> {
    let any = if server.is_ipv6() {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    };
    let socket = UdpSocket::bind(any).await?;
    socket.connect(server).await?;
    Ok(socket)
}

async fn run(
    mut transport: Transport,
    mut socket: UdpSocket,
    server: SocketAddr,
    mut commands: mpsc::Receiver<Command>,
    events: mpsc::Sender<ShellEvent>,
) {
    let mut buf = vec![0; 64 * 1024];
    let mut bound_at = Instant::now();
    let mut close_by: Option<Instant> = None;
    loop {
        let now = Instant::now();
        if close_by.is_some_and(|by| now >= by) {
            break;
        }
        let heard = transport
            .last_heard()
            .map_or(bound_at, |at| at.max(bound_at));
        if now.duration_since(heard) > QUIET {
            if let Ok(fresh) = bind(server).await {
                socket = fresh;
            }
            bound_at = now;
        }
        // A send can fail while the network is away. The transport sends it again.
        for datagram in transport.poll(now).unwrap_or_default() {
            let _ = socket.send(&datagram).await;
        }
        let wake = transport.next_wake(Instant::now());
        let wake = close_by.map_or(wake, |by| by.min(wake));
        tokio::select! {
            got = socket.recv(&mut buf) => {
                let Ok(n) = got else {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                let Ok(received) = transport.receive(&buf[..n], Instant::now()) else {
                    continue;
                };
                if !received.output.is_empty()
                    && events.send(ShellEvent::Data(received.output)).await.is_err()
                {
                    transport.close();
                    close_by.get_or_insert(Instant::now() + CLOSE_GRACE);
                }
                if received.ended {
                    // Confirm it, so the server doesn't have to wait for a timeout.
                    for datagram in transport.poll(Instant::now()).unwrap_or_default() {
                        let _ = socket.send(&datagram).await;
                    }
                    break;
                }
            }
            command = commands.recv() => match command {
                Some(Command::Keys(bytes)) => transport.keys(&bytes),
                Some(Command::Resize(cols, rows)) => transport.resize(cols, rows),
                Some(Command::Close) | None => {
                    if close_by.is_none() {
                        transport.close();
                        close_by = Some(Instant::now() + CLOSE_GRACE);
                    } else {
                        // The channel stays readable once closed: don't spin on it.
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }
            },
            () = sleep_until(wake.into()) => {}
        }
    }
    let _ = events.send(ShellEvent::Exit(0)).await;
    let _ = events.send(ShellEvent::Closed).await;
}
