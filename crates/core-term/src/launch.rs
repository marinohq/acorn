//! Running the plan: ask a running terminal, otherwise start one.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command as Process, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use crate::{Attempt, Command, LaunchSpec, TermError, Terminal, plan};

/// A terminal that doesn't answer by then isn't going to.
const ANSWER_TIME: Duration = Duration::from_secs(4);

/// Open `spec` in `terminal`. Blocks for a moment while a running terminal answers.
///
/// # Errors
/// [`TermError::NotInstalled`] if the terminal is missing (for tmux: not running), or
/// [`TermError::Io`] if it can't be started or the socket folder isn't private.
pub fn launch(terminal: Terminal, spec: &LaunchSpec) -> Result<(), TermError> {
    let socket = core_platform::runtime_dir()?.join("kitty.sock");
    for attempt in plan(terminal, spec, &socket)? {
        match attempt {
            Attempt::Ask(command) => {
                if ask(&command).is_some() {
                    return Ok(());
                }
            }
            Attempt::AskKitty {
                command,
                socket,
                color,
            } => {
                if let Some(window) = ask(&command) {
                    if let Some(color) = color {
                        color_kitty_tab(&socket, window.trim(), &color);
                    }
                    return Ok(());
                }
                remove_dead_socket(&socket);
            }
            Attempt::Start(command) => {
                return match start(&command) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        Err(TermError::NotInstalled(terminal.label()))
                    }
                    other => Ok(other?),
                };
            }
        }
    }
    Err(TermError::NotInstalled(match terminal {
        Terminal::Tmux => "A running tmux",
        other => other.label(),
    }))
}

fn start(command: &Command) -> std::io::Result<()> {
    let mut child = Process::new(&command.program)
        .args(&command.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Collect the exit status, or every closed terminal stays behind as a zombie.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Run a short command. Its output if it succeeded in time.
fn ask(command: &Command) -> Option<String> {
    let mut child = Process::new(&command.program)
        .args(&command.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let status = wait(&mut child, ANSWER_TIME)?;
    let mut out = String::new();
    // Bounded: the answers are an id at most.
    let _ = child.stdout.take()?.take(4096).read_to_string(&mut out);
    status.success().then_some(out)
}

fn wait(child: &mut Child, limit: Duration) -> Option<ExitStatus> {
    let until = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn color_kitty_tab(socket: &Path, window: &str, color: &str) {
    let address = format!("unix:{}", socket.display());
    let _ = ask(&Command::new(
        "kitten",
        &[
            "@",
            "--to",
            &address,
            "set-tab-color",
            "--match",
            &format!("window_id:{window}"),
            &format!("active_bg={color}"),
            &format!("inactive_bg={color}"),
        ],
    ));
}

/// Kitty can't listen on a socket file that a crashed one left behind; it then runs without
/// remote control, and every later server would open its own window.
fn remove_dead_socket(socket: &Path) {
    #[cfg(unix)]
    if socket.exists() && std::os::unix::net::UnixStream::connect(socket).is_err() {
        let _ = std::fs::remove_file(socket);
    }
    #[cfg(not(unix))]
    let _ = socket;
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_a_dead_socket_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kitty.sock");
        let live = std::os::unix::net::UnixListener::bind(&path).unwrap();
        remove_dead_socket(&path);
        assert!(path.exists());
        drop(live);
        // macOS can hand the open socket to a program that another test starts at that moment, and
        // it lives until that program ends.
        let until = Instant::now() + Duration::from_secs(5);
        while path.exists() && Instant::now() < until {
            remove_dead_socket(&path);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!path.exists());
    }

    #[test]
    fn a_terminal_that_never_answers_is_given_up_on() {
        let started = Instant::now();
        let mut child = Process::new("sleep").arg("30").spawn().unwrap();
        assert!(wait(&mut child, Duration::from_millis(60)).is_none());
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(ask(&Command::new("false", &[])).is_none());
        assert_eq!(ask(&Command::new("echo", &["7"])).unwrap().trim(), "7");
    }
}
