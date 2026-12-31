//! SSH port forwarding tunnels: Local (`-L`), Remote (`-R`), and Dynamic SOCKS5 (`-D`).
//!
//! All networking and forwarding run in pure Rust Tokio tasks with bounded buffers and
//! atomic byte counters — completely immune to JS-renderer memory leaks.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::{Session, SshError};

/// Live traffic and connection counters for a running tunnel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TunnelStats {
    pub active_connections: usize,
    pub total_connections: u64,
    pub bytes_tx: u64,
    pub bytes_rx: u64,
}

#[derive(Default)]
struct SharedStats {
    active_connections: AtomicUsize,
    total_connections: AtomicU64,
    bytes_tx: AtomicU64,
    bytes_rx: AtomicU64,
}

impl SharedStats {
    fn snapshot(&self) -> TunnelStats {
        TunnelStats {
            active_connections: self.active_connections.load(Ordering::Relaxed),
            total_connections: self.total_connections.load(Ordering::Relaxed),
            bytes_tx: self.bytes_tx.load(Ordering::Relaxed),
            bytes_rx: self.bytes_rx.load(Ordering::Relaxed),
        }
    }
}

/// Counts a connection for as long as it exists, also when its task is stopped from outside.
struct OpenConnection(Arc<SharedStats>);

impl OpenConnection {
    fn new(stats: &Arc<SharedStats>) -> Self {
        stats.active_connections.fetch_add(1, Ordering::Relaxed);
        stats.total_connections.fetch_add(1, Ordering::Relaxed);
        Self(Arc::clone(stats))
    }
}

impl Drop for OpenConnection {
    fn drop(&mut self) {
        self.0.active_connections.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Handle to a running port-forwarding tunnel. Dropping or calling [`ActiveTunnel::stop`]
/// shuts down the listener and ends the connections that go through it.
pub struct ActiveTunnel {
    bound_addr: Option<SocketAddr>,
    remote_bound_port: Option<u32>,
    remote_cancel: Option<(Arc<Session>, String, u32)>,
    stats: Arc<SharedStats>,
    shutdown_tx: watch::Sender<bool>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl ActiveTunnel {
    /// Local address bound by a Local or Dynamic SOCKS5 tunnel.
    #[must_use]
    pub fn bound_addr(&self) -> Option<SocketAddr> {
        self.bound_addr
    }

    /// Remote port bound on the SSH server for a Remote (`-R`) tunnel.
    #[must_use]
    pub fn remote_bound_port(&self) -> Option<u32> {
        self.remote_bound_port
    }

    /// Snapshot current connection and byte counters.
    #[must_use]
    pub fn stats(&self) -> TunnelStats {
        self.stats.snapshot()
    }

    /// Stop listening and end every connection that goes through the tunnel.
    pub fn stop(mut self) {
        self.cancel_internal();
    }

    fn cancel_internal(&mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(handle) = self.task.take() {
            handle.abort();
        }
        if let Some((session, addr, port)) = self.remote_cancel.take()
            && let Ok(rt) = tokio::runtime::Handle::try_current()
        {
            rt.spawn(async move {
                let _ = session.cancel_remote_forward(&addr, port).await;
            });
        }
    }
}

impl Drop for ActiveTunnel {
    fn drop(&mut self) {
        self.cancel_internal();
    }
}

/// Start a Local (`-L`) TCP port forward: listens on `bind_addr` and forwards each
/// incoming connection through `session` to `target_host:target_port`.
///
/// # Errors
/// Returns [`SshError::Channel`] if binding the local TCP socket fails.
pub async fn start_local_forward(
    session: Arc<Session>,
    bind_addr: &str,
    target_host: String,
    target_port: u16,
) -> Result<ActiveTunnel, SshError> {
    let listener = TcpListener::bind(bind_addr)
        .await
        .map_err(|e| SshError::Channel {
            message: format!("failed to bind local forward {bind_addr}: {e}"),
        })?;
    let bound_addr = listener.local_addr().ok();
    let stats = Arc::new(SharedStats::default());
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

    let stats_bg = Arc::clone(&stats);
    let task = tokio::spawn(async move {
        // Dropped with this task, which ends the connections too.
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => break,
                accepted = listener.accept() => {
                    let Ok((mut stream, peer)) = accepted else { break };
                    crate::proxy::at_once(&stream);
                    let session = Arc::clone(&session);
                    let host = target_host.clone();
                    let st = Arc::clone(&stats_bg);
                    let open = OpenConnection::new(&st);
                    while connections.try_join_next().is_some() {}
                    connections.spawn(async move {
                        let _open = open;
                        let res = session
                            .open_direct_tcpip(
                                &host,
                                u32::from(target_port),
                                &peer.ip().to_string(),
                                u32::from(peer.port()),
                            )
                            .await;
                        if let Ok(mut remote) = res
                            && let Ok((tx, rx)) = tokio::io::copy_bidirectional(&mut stream, &mut remote).await
                        {
                            st.bytes_tx.fetch_add(tx, Ordering::Relaxed);
                            st.bytes_rx.fetch_add(rx, Ordering::Relaxed);
                        }
                    });
                }
            }
        }
    });

    Ok(ActiveTunnel {
        bound_addr,
        remote_bound_port: None,
        remote_cancel: None,
        stats,
        shutdown_tx,
        task: Some(task),
    })
}

/// Start a Dynamic SOCKS5 (`-D`) proxy listening on `bind_addr`.
///
/// Implements RFC 1928 no-auth `CONNECT` for IPv4, IPv6, and domain-name targets.
///
/// # Errors
/// Returns [`SshError::Channel`] if binding the local TCP socket fails.
pub async fn start_dynamic_socks5(
    session: Arc<Session>,
    bind_addr: &str,
) -> Result<ActiveTunnel, SshError> {
    let listener = TcpListener::bind(bind_addr)
        .await
        .map_err(|e| SshError::Channel {
            message: format!("failed to bind SOCKS5 proxy {bind_addr}: {e}"),
        })?;
    let bound_addr = listener.local_addr().ok();
    let stats = Arc::new(SharedStats::default());
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

    let stats_bg = Arc::clone(&stats);
    let task = tokio::spawn(async move {
        // Dropped with this task, which ends the connections too.
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => break,
                accepted = listener.accept() => {
                    let Ok((stream, peer)) = accepted else { break };
                    crate::proxy::at_once(&stream);
                    let session = Arc::clone(&session);
                    let st = Arc::clone(&stats_bg);
                    let open = OpenConnection::new(&st);
                    while connections.try_join_next().is_some() {}
                    connections.spawn(async move {
                        let _open = open;
                        let _ = handle_socks5_conn(stream, peer, session, st).await;
                    });
                }
            }
        }
    });

    Ok(ActiveTunnel {
        bound_addr,
        remote_bound_port: None,
        remote_cancel: None,
        stats,
        shutdown_tx,
        task: Some(task),
    })
}

/// Start a Remote (`-R`) port forward on the SSH server.
///
/// # Errors
/// Returns [`SshError::Channel`] if the server rejects the remote forward request.
pub async fn start_remote_forward(
    session: Arc<Session>,
    remote_bind_addr: &str,
    remote_port: u16,
    local_target_host: String,
    local_target_port: u16,
) -> Result<ActiveTunnel, SshError> {
    let bound_port = session
        .register_remote_forward(
            remote_bind_addr,
            u32::from(remote_port),
            local_target_host,
            local_target_port,
        )
        .await?;
    let stats = Arc::new(SharedStats::default());
    let (shutdown_tx, _shutdown_rx) = watch::channel(false);
    Ok(ActiveTunnel {
        bound_addr: None,
        remote_bound_port: Some(bound_port),
        remote_cancel: Some((session, remote_bind_addr.to_owned(), bound_port)),
        stats,
        shutdown_tx,
        task: None,
    })
}

async fn handle_socks5_conn(
    mut stream: TcpStream,
    peer: SocketAddr,
    session: Arc<Session>,
    stats: Arc<SharedStats>,
) -> std::io::Result<()> {
    // 1. Greeting: VER(1) NMETHODS(1) METHODS(1..255)
    let mut header = [0u8; 2];
    stream.read_exact(&mut header).await?;
    if header[0] != 0x05 {
        return Ok(());
    }
    let nmethods = usize::from(header[1]);
    let mut methods = vec![0u8; nmethods];
    stream.read_exact(&mut methods).await?;
    if !methods.contains(&0x00) {
        stream.write_all(&[0x05, 0xFF]).await?;
        return Ok(());
    }
    stream.write_all(&[0x05, 0x00]).await?;

    // 2. Request: VER(1) CMD(1) RSV(1) ATYP(1) DST.ADDR DST.PORT(2)
    let mut req = [0u8; 4];
    stream.read_exact(&mut req).await?;
    if req[0] != 0x05 || req[1] != 0x01 {
        // Only CONNECT (0x01) is supported.
        stream
            .write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
            .await?;
        return Ok(());
    }

    let target_host = match req[3] {
        0x01 => {
            let mut ip = [0u8; 4];
            stream.read_exact(&mut ip).await?;
            Ipv4Addr::from(ip).to_string()
        }
        0x03 => {
            let len = usize::from(stream.read_u8().await?);
            let mut domain = vec![0u8; len];
            stream.read_exact(&mut domain).await?;
            String::from_utf8(domain).unwrap_or_default()
        }
        0x04 => {
            let mut ip = [0u8; 16];
            stream.read_exact(&mut ip).await?;
            Ipv6Addr::from(ip).to_string()
        }
        _ => {
            stream
                .write_all(&[0x05, 0x08, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await?;
            return Ok(());
        }
    };
    let target_port = stream.read_u16().await?;

    let remote_res = session
        .open_direct_tcpip(
            &target_host,
            u32::from(target_port),
            &peer.ip().to_string(),
            u32::from(peer.port()),
        )
        .await;

    let mut remote = match remote_res {
        Ok(r) => r,
        Err(_) => {
            stream
                .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await?;
            return Ok(());
        }
    };

    // Success reply
    stream
        .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
        .await?;

    if let Ok((tx, rx)) = tokio::io::copy_bidirectional(&mut stream, &mut remote).await {
        stats.bytes_tx.fetch_add(tx, Ordering::Relaxed);
        stats.bytes_rx.fetch_add(rx, Ordering::Relaxed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_stats_snapshot_tracks_counters() {
        let s = SharedStats::default();
        s.active_connections.fetch_add(2, Ordering::Relaxed);
        s.total_connections.fetch_add(5, Ordering::Relaxed);
        s.bytes_tx.fetch_add(1024, Ordering::Relaxed);
        s.bytes_rx.fetch_add(4096, Ordering::Relaxed);
        assert_eq!(
            s.snapshot(),
            TunnelStats {
                active_connections: 2,
                total_connections: 5,
                bytes_tx: 1024,
                bytes_rx: 4096,
            }
        );
    }
}
