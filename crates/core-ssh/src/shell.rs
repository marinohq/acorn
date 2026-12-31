//! Interactive PTY shell streaming API and non-interactive command execution.
//!
//! Agent forwarding is never requested on any channel. Terminal I/O is never logged.

use russh::client::Msg;
use russh::{Channel, ChannelMsg, Sig};
use tokio::sync::mpsc;

use crate::SshError;

/// Default bounded capacity for [`ShellEvent`] and command channels.
pub const DEFAULT_SHELL_CHANNEL_CAPACITY: usize = 256;

/// PTY parameters requested when opening an interactive shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PtyRequest {
    /// `TERM` environment string (e.g. `"xterm-256color"`).
    pub term: String,
    /// Terminal width in columns.
    pub cols: u32,
    /// Terminal height in rows.
    pub rows: u32,
}

impl Default for PtyRequest {
    fn default() -> Self {
        Self {
            term: "xterm-256color".into(),
            cols: 80,
            rows: 24,
        }
    }
}

/// Events streamed from a remote PTY shell over a bounded channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellEvent {
    /// Raw stdout / PTY output bytes.
    Data(Vec<u8>),
    /// Raw stderr (extended data type 1) bytes.
    Stderr(Vec<u8>),
    /// Remote process exit status.
    Exit(u32),
    /// Channel closed by remote or local side.
    Closed,
}

/// Output of a non-interactive [`crate::Session::exec`] call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecOutput {
    /// Standard output bytes.
    pub stdout: Vec<u8>,
    /// Standard error bytes.
    pub stderr: Vec<u8>,
    /// Exit status reported by the server, if any.
    pub exit_status: Option<u32>,
}

const NO_TERMINAL: &str = "The server gave no terminal. Some programs won't work.\r\n";
const NO_SHELL: &str = "The server refused to start a shell.\r\n";

enum ShellCommand {
    Write(Vec<u8>),
    Resize { cols: u32, rows: u32 },
    Close,
}

/// Cloneable write/control half of a [`Shell`], usable concurrently while reading events.
#[derive(Clone, Debug)]
pub struct ShellWriter {
    cmd_tx: mpsc::Sender<ShellCommand>,
}

impl ShellWriter {
    /// Write input bytes to the remote shell.
    ///
    /// # Errors
    /// Returns [`SshError::Closed`] if the shell channel is closed.
    pub async fn write(&self, data: &[u8]) -> Result<(), SshError> {
        self.cmd_tx
            .send(ShellCommand::Write(data.to_vec()))
            .await
            .map_err(|_| SshError::Closed)
    }

    /// Notify the remote PTY of a window size change.
    ///
    /// # Errors
    /// Returns [`SshError::Closed`] if the shell channel is closed.
    pub async fn resize(&self, cols: u32, rows: u32) -> Result<(), SshError> {
        self.cmd_tx
            .send(ShellCommand::Resize { cols, rows })
            .await
            .map_err(|_| SshError::Closed)
    }

    /// Request graceful closure of the shell channel.
    ///
    /// # Errors
    /// Returns [`SshError::Closed`] if the shell channel is already closed.
    pub async fn close(&self) -> Result<(), SshError> {
        self.cmd_tx
            .send(ShellCommand::Close)
            .await
            .map_err(|_| SshError::Closed)
    }
}

/// The exit code a shell would report for a process ended by `signal`: 128 plus its number.
fn signal_exit_code(signal: &Sig) -> u32 {
    128 + match signal {
        Sig::HUP => 1,
        Sig::INT => 2,
        Sig::QUIT => 3,
        Sig::ILL => 4,
        Sig::ABRT => 6,
        Sig::FPE => 8,
        Sig::KILL => 9,
        Sig::USR1 => 10,
        Sig::SEGV => 11,
        Sig::PIPE => 13,
        Sig::ALRM => 14,
        Sig::TERM => 15,
        Sig::Custom(_) => 0,
    }
}

/// An open interactive PTY shell backed by bounded `mpsc` channels for backpressure.
#[derive(Debug)]
pub struct Shell {
    writer: ShellWriter,
    events: mpsc::Receiver<ShellEvent>,
}

impl Shell {
    pub(crate) fn spawn(mut channel: Channel<Msg>, capacity: usize) -> Self {
        let cap = capacity.max(1);
        let (cmd_tx, mut cmd_rx) = mpsc::channel::<ShellCommand>(cap);
        let (event_tx, event_rx) = mpsc::channel::<ShellEvent>(cap);

        tokio::spawn(async move {
            // The first answer is about the terminal, the second about the shell. Nothing else
            // here asks for one.
            let mut answers = 0;
            loop {
                tokio::select! {
                    cmd = cmd_rx.recv() => {
                        match cmd {
                            Some(ShellCommand::Write(bytes)) => {
                                if channel.data(bytes.as_slice()).await.is_err() {
                                    let _ = event_tx.send(ShellEvent::Closed).await;
                                    break;
                                }
                            }
                            Some(ShellCommand::Resize { cols, rows }) => {
                                tracing::debug!(cols, rows, "resizing pty");
                                if channel.window_change(cols, rows, 0, 0).await.is_err() {
                                    let _ = event_tx.send(ShellEvent::Closed).await;
                                    break;
                                }
                            }
                            Some(ShellCommand::Close) | None => {
                                let _ = channel.eof().await;
                                let _ = channel.close().await;
                                let _ = event_tx.send(ShellEvent::Closed).await;
                                break;
                            }
                        }
                    }
                    msg = channel.wait() => {
                        match msg {
                            Some(ChannelMsg::Data { data }) => {
                                if event_tx.send(ShellEvent::Data(data.to_vec())).await.is_err() {
                                    let _ = channel.close().await;
                                    break;
                                }
                            }
                            Some(ChannelMsg::ExtendedData { data, ext }) => {
                                let ev = if ext == 1 {
                                    ShellEvent::Stderr(data.to_vec())
                                } else {
                                    ShellEvent::Data(data.to_vec())
                                };
                                if event_tx.send(ev).await.is_err() {
                                    let _ = channel.close().await;
                                    break;
                                }
                            }
                            Some(ChannelMsg::ExitStatus { exit_status }) => {
                                if event_tx.send(ShellEvent::Exit(exit_status)).await.is_err() {
                                    let _ = channel.close().await;
                                    break;
                                }
                            }
                            // Killed on the server: ended there, not a lost connection.
                            Some(ChannelMsg::ExitSignal { signal_name, .. }) => {
                                let code = signal_exit_code(&signal_name);
                                if event_tx.send(ShellEvent::Exit(code)).await.is_err() {
                                    let _ = channel.close().await;
                                    break;
                                }
                            }
                            Some(ChannelMsg::Close) | None => {
                                let _ = event_tx.send(ShellEvent::Closed).await;
                                break;
                            }
                            Some(ChannelMsg::Success) => answers += 1,
                            Some(ChannelMsg::Failure) => {
                                answers += 1;
                                if answers == 1 {
                                    let _ = event_tx.send(ShellEvent::Stderr(NO_TERMINAL.into())).await;
                                    continue;
                                }
                                // With an exit it is over, and not a connection to bring back.
                                for event in [
                                    ShellEvent::Stderr(NO_SHELL.into()),
                                    ShellEvent::Exit(1),
                                    ShellEvent::Closed,
                                ] {
                                    let _ = event_tx.send(event).await;
                                }
                                let _ = channel.close().await;
                                break;
                            }
                            Some(_) => {}
                        }
                    }
                }
            }
            tracing::debug!("shell channel driver exited");
        });

        Self {
            writer: ShellWriter { cmd_tx },
            events: event_rx,
        }
    }

    /// Write input bytes to the remote shell.
    ///
    /// # Errors
    /// Returns [`SshError::Closed`] if the shell channel is closed.
    pub async fn write(&self, data: &[u8]) -> Result<(), SshError> {
        self.writer.write(data).await
    }

    /// Notify the remote PTY of a window size change.
    ///
    /// # Errors
    /// Returns [`SshError::Closed`] if the shell channel is closed.
    pub async fn resize(&self, cols: u32, rows: u32) -> Result<(), SshError> {
        self.writer.resize(cols, rows).await
    }

    /// Request graceful closure of the shell channel.
    ///
    /// # Errors
    /// Returns [`SshError::Closed`] if the shell channel is already closed.
    pub async fn close(&self) -> Result<(), SshError> {
        self.writer.close().await
    }

    /// Receive the next [`ShellEvent`] from the bounded event stream.
    pub async fn next_event(&mut self) -> Option<ShellEvent> {
        self.events.recv().await
    }

    /// Split into a cloneable [`ShellWriter`] and the bounded event receiver.
    #[must_use]
    pub fn into_parts(self) -> (ShellWriter, mpsc::Receiver<ShellEvent>) {
        (self.writer, self.events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_killed_program_reports_what_a_shell_would() {
        for (signal, code) in [
            (Sig::HUP, 129),
            (Sig::INT, 130),
            (Sig::QUIT, 131),
            (Sig::ILL, 132),
            (Sig::ABRT, 134),
            (Sig::FPE, 136),
            (Sig::KILL, 137),
            (Sig::USR1, 138),
            (Sig::SEGV, 139),
            (Sig::PIPE, 141),
            (Sig::ALRM, 142),
            (Sig::TERM, 143),
            (Sig::Custom("XCPU".into()), 128),
        ] {
            assert_eq!(signal_exit_code(&signal), code, "{signal:?}");
        }
    }
}
