#![allow(clippy::unwrap_used)]

use super::*;

fn spec(title: &str) -> LaunchSpec {
    LaunchSpec {
        title: title.into(),
        program: "/opt/acorn/acorn-tui".into(),
        args: vec!["connect".into(), "0190-id".into()],
        color: Some("#c4352f".into()),
    }
}

fn args(a: &Attempt) -> Vec<String> {
    let (Attempt::Ask(c) | Attempt::Start(c) | Attempt::AskKitty { command: c, .. }) = a;
    c.args
        .iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn every_terminal_ends_with_the_exact_command() {
    for t in Terminal::ALL {
        if t == Terminal::System {
            continue;
        }
        for attempt in plan(t, &spec("web"), Path::new("/run/a/kitty.sock")).unwrap() {
            let args = args(&attempt);
            let tail = &args[args.len() - 3..];
            assert_eq!(
                tail,
                ["/opt/acorn/acorn-tui", "connect", "0190-id"],
                "{t:?}"
            );
        }
    }
}

#[test]
fn a_running_terminal_is_asked_before_a_new_one_starts() {
    for t in [Terminal::Kitty, Terminal::Ghostty, Terminal::WezTerm] {
        let plan = plan(t, &spec("web"), Path::new("/run/a/kitty.sock")).unwrap();
        assert!(!matches!(plan[0], Attempt::Start(_)), "{t:?}");
        assert!(matches!(plan.last(), Some(Attempt::Start(_))), "{t:?}");
    }
}

#[test]
fn kitty_is_only_controlled_through_our_socket() {
    let plan = plan(
        Terminal::Kitty,
        &spec("web"),
        Path::new("/run/a/kitty.sock"),
    )
    .unwrap();
    let start = args(&plan[1]);
    assert!(start.contains(&"allow_remote_control=socket-only".to_owned()));
    assert!(start.contains(&"unix:/run/a/kitty.sock".to_owned()));
}

#[test]
fn a_server_name_cannot_start_a_second_windows_terminal_command() {
    let c = windows_terminal(&spec("web; new-tab calc.exe"));
    let args: Vec<_> = c.args.iter().map(|a| a.to_str().unwrap()).collect();
    assert!(args.contains(&"--title=web\\; new-tab calc.exe"));
    assert!(args.windows(2).any(|w| w == ["--tabColor", "#c4352f"]));
    assert!(!args.contains(&"-e"), "wt has no such option");
}

#[test]
fn a_server_name_cannot_run_a_command_through_tmux() {
    let title = |name| {
        let plan = plan(Terminal::Tmux, &spec(name), Path::new("/run/a/kitty.sock")).unwrap();
        args(&plan[0])[2].clone()
    };
    assert_eq!(title("#(reboot)"), "##(reboot)");
    assert_eq!(title("##(reboot)"), "####(reboot)");
    assert_eq!(title("db #{pid} 1"), "db ##{pid} 1");
    // At the end of an argument, `;` would end the command.
    assert_eq!(title("web;"), r"web\;");
    assert_eq!(title("a;b"), "a;b");
}

#[test]
fn an_argument_ending_in_a_semicolon_reaches_tmux_whole() {
    let mut spec = spec("web");
    spec.args = vec!["--vault".into(), "/home/me/odd;".into()];
    let plan = plan(Terminal::Tmux, &spec, Path::new("/run/a/kitty.sock")).unwrap();
    assert_eq!(args(&plan[0]).last().unwrap(), r"/home/me/odd\;");
}

#[test]
fn mac_terminal_quotes_every_word_twice() {
    let mut s = spec("web");
    s.program = "/Applications/It's \"A\".app/acorn-tui".into();
    let c = apple_script(&s);
    assert_eq!(
        c.args[1].to_str().unwrap(),
        r#"tell application "Terminal" to do script "exec '/Applications/It'\\''s \"A\".app/acorn-tui' 'connect' '0190-id'""#
    );
}

#[test]
fn system_terminals_get_the_option_they_understand() {
    let first = |program: &str| {
        let c = system_command(Path::new(program), &spec("web"));
        c.args[0].to_string_lossy().into_owned()
    };
    assert_eq!(first("/usr/bin/gnome-terminal"), "--");
    assert_eq!(first("/usr/bin/foot"), "/opt/acorn/acorn-tui");
    assert_eq!(first("/usr/bin/xterm"), "-e");
}

#[test]
fn only_terminals_that_exist_on_a_system_are_offered() {
    assert!(!Terminal::Kitty.exists_on(Platform::Windows));
    assert!(!Terminal::Tmux.exists_on(Platform::Windows));
    assert!(!Terminal::WindowsTerminal.exists_on(Platform::Unix));
    for t in Terminal::ALL {
        assert_eq!(Terminal::from_id(t.id()), t);
        // The id the interface gets must be the id it sends back.
        assert_eq!(serde_json::to_value(t).unwrap(), t.id());
    }
    assert_eq!(Terminal::from_id("removed"), Terminal::System);
}
