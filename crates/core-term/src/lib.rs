//! Open a server in the user's own terminal.
//!
//! The terminal runs `acorn-tui connect <host>`, so the vault and the host-key rules stay the
//! same everywhere. A terminal that is already running is asked first; if that fails, a new one
//! is started.
//!
//! Safety: Kitty is only ever started with `allow_remote_control=socket-only`, on a socket in a
//! private folder. Commands are lists of arguments and never go through a shell, except for
//! macOS Terminal, which offers nothing else (see [`apple_script`]).

mod launch;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use core_platform::{Platform, find_program};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use launch::launch;

#[derive(Debug, Error)]
pub enum TermError {
    #[error("{0} is not installed")]
    NotInstalled(&'static str),
    #[error("could not start the terminal: {0}")]
    Io(#[from] std::io::Error),
}

/// What to run, and how the tab should look.
#[derive(Clone, Debug)]
pub struct LaunchSpec {
    pub title: String,
    pub program: PathBuf,
    pub args: Vec<OsString>,
    /// `#rrggbb` for the tab, so production is clear there too.
    pub color: Option<String>,
}

/// A terminal Acorn can open servers in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Terminal {
    Kitty,
    Ghostty,
    #[serde(rename = "wezterm")]
    WezTerm,
    Alacritty,
    WindowsTerminal,
    Tmux,
    /// `$TERMINAL`, or whatever the system offers.
    System,
}

impl Terminal {
    const ALL: [Self; 7] = [
        Self::WindowsTerminal,
        Self::Kitty,
        Self::Ghostty,
        Self::WezTerm,
        Self::Alacritty,
        Self::Tmux,
        Self::System,
    ];

    /// The stable id saved with a host. Unknown ids mean the system terminal.
    #[must_use]
    pub fn from_id(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|t| t.id() == id)
            .unwrap_or(Self::System)
    }

    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Kitty => "kitty",
            Self::Ghostty => "ghostty",
            Self::WezTerm => "wezterm",
            Self::Alacritty => "alacritty",
            Self::WindowsTerminal => "windows-terminal",
            Self::Tmux => "tmux",
            Self::System => "system",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Kitty => "Kitty",
            Self::Ghostty => "Ghostty",
            Self::WezTerm => "WezTerm",
            Self::Alacritty => "Alacritty",
            Self::WindowsTerminal => "Windows Terminal",
            Self::Tmux => "tmux",
            Self::System => "System terminal",
        }
    }

    /// What opening a second server does there, in one line.
    #[must_use]
    pub const fn note(self) -> &'static str {
        match self {
            Self::Kitty => "New tabs in one Kitty window",
            Self::WezTerm => "New tab if WezTerm is running",
            Self::WindowsTerminal => "New tabs in one window",
            Self::Tmux => "New window in your running tmux",
            Self::Ghostty | Self::Alacritty | Self::System => "New window each time",
        }
    }

    const fn program(self) -> &'static str {
        match self {
            Self::Kitty => "kitty",
            Self::Ghostty => "ghostty",
            Self::WezTerm => "wezterm",
            Self::Alacritty => "alacritty",
            Self::WindowsTerminal => "wt",
            Self::Tmux => "tmux",
            Self::System => "",
        }
    }

    /// Whether it exists for this system at all.
    const fn exists_on(self, platform: Platform) -> bool {
        match self {
            Self::WindowsTerminal => matches!(platform, Platform::Windows),
            Self::Kitty | Self::Ghostty | Self::Tmux => !matches!(platform, Platform::Windows),
            Self::WezTerm | Self::Alacritty | Self::System => true,
        }
    }
}

/// A terminal for the picker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DetectedTerminal {
    pub id: Terminal,
    pub label: &'static str,
    pub note: &'static str,
    pub available: bool,
}

/// Terminals that exist for this system, and whether they are installed.
#[must_use]
pub fn detect_terminals() -> Vec<DetectedTerminal> {
    Terminal::ALL
        .into_iter()
        .filter(|t| t.exists_on(Platform::current()))
        .map(|t| DetectedTerminal {
            id: t,
            label: t.label(),
            note: t.note(),
            available: match t {
                Terminal::System => system_terminal().is_some(),
                _ => find_program(t.program()).is_some(),
            },
        })
        .collect()
}

/// One way to open the session.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Attempt {
    /// Ask a running terminal. It answers at once, and fails if none is running.
    Ask(Command),
    /// Like `Ask`, and the answer is the id of a new Kitty window whose tab gets a colour.
    AskKitty {
        command: Command,
        socket: PathBuf,
        color: Option<String>,
    },
    /// Start a terminal, which keeps running.
    Start(Command),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Command {
    program: PathBuf,
    args: Vec<OsString>,
}

impl Command {
    fn new(program: impl Into<PathBuf>, args: &[&str]) -> Self {
        Self {
            program: program.into(),
            args: args.iter().map(OsString::from).collect(),
        }
    }

    /// Append the session's own command.
    fn running(mut self, spec: &LaunchSpec) -> Self {
        self.args.push(spec.program.clone().into_os_string());
        self.args.extend(spec.args.iter().cloned());
        self
    }
}

/// The ways to open `spec` in `terminal`, best first. `socket` is Acorn's own Kitty socket.
fn plan(terminal: Terminal, spec: &LaunchSpec, socket: &Path) -> Result<Vec<Attempt>, TermError> {
    let title = spec.title.as_str();
    Ok(match terminal {
        Terminal::Kitty => {
            let address = format!("unix:{}", socket.display());
            let ask = Command::new(
                "kitten",
                &[
                    "@",
                    "--to",
                    &address,
                    "launch",
                    "--type=tab",
                    &format!("--tab-title={title}"),
                    &format!("--title={title}"),
                    "--",
                ],
            );
            let start = Command::new(
                "kitty",
                &[
                    "-o",
                    "allow_remote_control=socket-only",
                    "--listen-on",
                    &address,
                    &format!("--title={title}"),
                    "--",
                ],
            );
            vec![
                Attempt::AskKitty {
                    command: ask.running(spec),
                    socket: socket.to_path_buf(),
                    color: spec.color.clone(),
                },
                Attempt::Start(start.running(spec)),
            ]
        }
        Terminal::Ghostty => {
            let title = format!("--title={title}");
            vec![
                Attempt::Ask(Command::new("ghostty", &["+new-window", &title, "-e"]).running(spec)),
                Attempt::Start(Command::new("ghostty", &[&title, "-e"]).running(spec)),
            ]
        }
        Terminal::WezTerm => vec![
            Attempt::Ask(
                Command::new("wezterm", &["cli", "--no-auto-start", "spawn", "--"]).running(spec),
            ),
            Attempt::Start(Command::new("wezterm", &["start", "--"]).running(spec)),
        ],
        Terminal::Alacritty => {
            let title = format!("--title={title}");
            let window = |head: &[&str]| {
                let mut args = head.to_vec();
                args.extend([title.as_str(), "-e"]);
                Command::new("alacritty", &args).running(spec)
            };
            let start = Attempt::Start(window(&[]));
            if cfg!(windows) {
                vec![start]
            } else {
                vec![Attempt::Ask(window(&["msg", "create-window"])), start]
            }
        }
        Terminal::WindowsTerminal => vec![Attempt::Start(windows_terminal(spec))],
        Terminal::Tmux => vec![Attempt::Ask(tmux(spec))],
        Terminal::System => {
            let program = system_terminal().ok_or(TermError::NotInstalled("a terminal"))?;
            vec![Attempt::Start(system_command(&program, spec))]
        }
    })
}

/// tmux reads formats in a window's name, and `#(…)` there runs a command: `##` is a plain `#`.
/// An argument that ends in `;` would end the command. In the program's own words `#` means nothing.
fn tmux(spec: &LaunchSpec) -> Command {
    let title = spec.title.replace('#', "##");
    let mut command = Command::new("tmux", &["new-window", "-n", &title, "--"]).running(spec);
    for arg in &mut command.args {
        if let Some(text) = arg.to_str().and_then(|t| t.strip_suffix(';')) {
            *arg = format!("{text}\\;").into();
        }
    }
    command
}

/// `;` separates commands in `wt`, wherever it appears. Escaped, it is an ordinary character,
/// so a server name can never start a second command.
fn windows_terminal(spec: &LaunchSpec) -> Command {
    let title = format!("--title={}", spec.title);
    let mut args = vec!["-w", "acorn", "new-tab", title.as_str()];
    if let Some(color) = &spec.color {
        args.extend(["--tabColor", color]);
    }
    args.push("--suppressApplicationTitle");
    let mut command = Command::new("wt", &args).running(spec);
    for arg in &mut command.args {
        if let Some(text) = arg.to_str()
            && text.contains(';')
        {
            *arg = text.replace(';', "\\;").into();
        }
    }
    command
}

fn system_terminal() -> Option<PathBuf> {
    if let Some(chosen) = std::env::var_os("TERMINAL").filter(|t| !t.is_empty()) {
        let path = PathBuf::from(&chosen);
        if path.is_absolute() && path.is_file() {
            return Some(path);
        }
        if let Some(found) = chosen.to_str().and_then(find_program) {
            return Some(found);
        }
    }
    let candidates: &[&str] = match Platform::current() {
        Platform::MacOs => &["osascript"],
        Platform::Windows => &["wt", "conhost"],
        Platform::Unix => &[
            "xdg-terminal-exec",
            "ptyxis",
            "konsole",
            "gnome-terminal",
            "kitty",
            "ghostty",
            "foot",
            "wezterm",
            "alacritty",
            "xterm",
        ],
    };
    candidates.iter().find_map(|c| find_program(c))
}

fn system_command(program: &Path, spec: &LaunchSpec) -> Command {
    let name = program.file_stem().and_then(|n| n.to_str()).unwrap_or("");
    let args: &[&str] = match name {
        "wt" => return windows_terminal(spec),
        "osascript" => return apple_script(spec),
        "gnome-terminal" | "ptyxis" => &["--"],
        "wezterm" => &["start", "--"],
        "xdg-terminal-exec" | "foot" | "kitty" | "conhost" => &[],
        _ => &["-e"],
    };
    Command::new(program, args).running(spec)
}

/// macOS Terminal takes a command only as text typed into a shell. Every word is quoted for the
/// shell, and the result again for AppleScript.
fn apple_script(spec: &LaunchSpec) -> Command {
    let words = std::iter::once(spec.program.as_os_str()).chain(spec.args.iter().map(|a| &**a));
    let line = words
        .map(|w| format!("'{}'", w.to_string_lossy().replace('\'', r"'\''")))
        .collect::<Vec<_>>()
        .join(" ");
    let quoted = line.replace('\\', r"\\").replace('"', "\\\"");
    Command::new(
        "osascript",
        &[
            "-e",
            &format!("tell application \"Terminal\" to do script \"exec {quoted}\""),
            "-e",
            "tell application \"Terminal\" to activate",
        ],
    )
}

#[cfg(test)]
mod tests;
