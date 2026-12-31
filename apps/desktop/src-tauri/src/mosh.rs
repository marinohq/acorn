//! Terminals over Mosh, for hosts that ask for it. Files and tunnels stay on SSH.

use core_mosh::{BootstrapOptions, MoshError, MoshWriter, bootstrap_over_ssh};
use core_ssh::{ConnectTarget, Session, ShellEvent, ShellWriter};
use tokio::sync::mpsc;

/// Where a terminal's keystrokes go.
#[derive(Clone)]
pub(crate) enum ShellInput {
    Ssh(ShellWriter),
    Mosh(MoshWriter),
}

impl ShellInput {
    pub(crate) async fn write(&self, data: &[u8]) -> Result<(), String> {
        match self {
            Self::Ssh(w) => w.write(data).await.map_err(|e| e.to_string()),
            Self::Mosh(w) => w.write(data).await.map_err(|e| e.to_string()),
        }
    }

    pub(crate) async fn resize(&self, cols: u32, rows: u32) -> Result<(), String> {
        match self {
            Self::Ssh(w) => w.resize(cols, rows).await.map_err(|e| e.to_string()),
            Self::Mosh(w) => w.resize(cols, rows).await.map_err(|e| e.to_string()),
        }
    }

    pub(crate) async fn close(&self) -> Result<(), String> {
        match self {
            Self::Ssh(w) => w.close().await.map_err(|e| e.to_string()),
            Self::Mosh(w) => w.close().await.map_err(|e| e.to_string()),
        }
    }
}

/// Start `mosh-server` over the SSH session and connect to it. The error says, for the
/// user, why the terminal uses SSH instead.
pub(crate) async fn open(
    session: &Session,
    target: &ConnectTarget,
    cols: u32,
    rows: u32,
) -> Result<(ShellInput, mpsc::Receiver<ShellEvent>), String> {
    if !target.jump_chain.is_empty() {
        return Err("Mosh can't go through a jump host, so this session uses SSH.".to_owned());
    }
    let start = async {
        let bootstrap = bootstrap_over_ssh(session, &BootstrapOptions::default()).await?;
        let addr = tokio::net::lookup_host((target.host.as_str(), bootstrap.udp_port))
            .await?
            .next()
            .ok_or(MoshError::NoReply)?;
        core_mosh::connect(addr, &bootstrap, cols, rows).await
    };
    match start.await {
        Ok((writer, events)) => Ok((ShellInput::Mosh(writer), events)),
        Err(MoshError::BootstrapParse) => {
            Err("mosh-server isn't installed on this server, so this session uses SSH.".to_owned())
        }
        Err(MoshError::NoReply) => Err(
            "Mosh got no answer. A firewall may block UDP ports 60000–61000. This session uses SSH."
                .to_owned(),
        ),
        Err(e) => Err(format!("Mosh didn't start ({e}), so this session uses SSH.")),
    }
}
