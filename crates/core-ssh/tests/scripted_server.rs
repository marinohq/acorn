//! Shells and sign-in questions against a server that does exactly what a test asks for.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::borrow::Cow;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use core_domain::{Hostname, KnownHost, KnownHostMarker, Port, Timestamp, Username};
use core_ssh::{
    AuthMethod, AuthPromptRequest, AuthPrompter, ConnectError, ConnectTarget, PromptFuture,
    PtyRequest, Session, Shell, ShellEvent, SshConfig, SshError, TrustSnapshot, connect,
    connect_interactive,
};
use russh::keys::{Algorithm, PrivateKey};
use russh::server::{self, Auth, Msg, Response};
use russh::{Channel, ChannelId, ChannelOpenFailure, MethodKind, MethodSet, Pty, Sig};
use secrecy::SecretString;
use tokio::net::TcpListener;
use tokio::time::timeout;

const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Default, PartialEq)]
enum Refuses {
    #[default]
    Nothing,
    Channels,
    Requests,
}

/// How many values each sign-in question asks for, and how many questions there are.
#[derive(Clone, Copy)]
struct Questions {
    rounds: usize,
    fields: usize,
}

#[derive(Clone, Default)]
struct Script {
    refuses: Refuses,
    questions: Option<Questions>,
    /// What the client asked for and answered, in order.
    seen: Arc<Mutex<Vec<String>>>,
    asked: Arc<AtomicUsize>,
}

impl Script {
    fn note(&self, what: String) {
        self.seen.lock().unwrap().push(what);
    }

    fn answer(&self, id: ChannelId, session: &mut server::Session) -> Result<(), russh::Error> {
        if self.refuses == Refuses::Requests {
            session.channel_failure(id)
        } else {
            session.channel_success(id)
        }
    }
}

impl server::Handler for Script {
    type Error = russh::Error;

    async fn auth_password(&mut self, _: &str, _: &str) -> Result<Auth, Self::Error> {
        if self.questions.is_none() {
            return Ok(Auth::Accept);
        }
        Ok(Auth::Reject {
            proceed_with_methods: Some(MethodSet::from(&[MethodKind::KeyboardInteractive][..])),
            partial_success: false,
        })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _: &str,
        _: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        let Some(Questions { rounds, fields }) = self.questions else {
            return Ok(Auth::reject());
        };
        if let Some(answers) = response {
            let all: Vec<_> = answers
                .map(|a| String::from_utf8_lossy(&a).into_owned())
                .collect();
            self.note(all.join(","));
        }
        if self.asked.fetch_add(1, Ordering::SeqCst) >= rounds {
            return Ok(Auth::Accept);
        }
        Ok(Auth::Partial {
            name: "Check".into(),
            instructions: "".into(),
            prompts: Cow::Owned(
                (0..fields)
                    .map(|n| (format!("Code {n}: ").into(), true))
                    .collect(),
            ),
        })
    }

    async fn channel_open_session(
        &mut self,
        _: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut server::Session,
    ) -> Result<(), Self::Error> {
        if self.refuses == Refuses::Channels {
            reply
                .reject(ChannelOpenFailure::AdministrativelyProhibited)
                .await;
        } else {
            reply.accept().await;
        }
        Ok(())
    }

    async fn pty_request(
        &mut self,
        id: ChannelId,
        term: &str,
        cols: u32,
        rows: u32,
        _: u32,
        _: u32,
        _: &[(Pty, u32)],
        session: &mut server::Session,
    ) -> Result<(), Self::Error> {
        self.note(format!("pty {term} {cols}x{rows}"));
        self.answer(id, session)
    }

    async fn env_request(
        &mut self,
        _: ChannelId,
        name: &str,
        value: &str,
        _: &mut server::Session,
    ) -> Result<(), Self::Error> {
        self.note(format!("env {name}={value}"));
        Ok(())
    }

    async fn window_change_request(
        &mut self,
        _: ChannelId,
        cols: u32,
        rows: u32,
        _: u32,
        _: u32,
        _: &mut server::Session,
    ) -> Result<(), Self::Error> {
        self.note(format!("size {cols}x{rows}"));
        Ok(())
    }

    async fn shell_request(
        &mut self,
        id: ChannelId,
        session: &mut server::Session,
    ) -> Result<(), Self::Error> {
        self.answer(id, session)
    }

    async fn exec_request(
        &mut self,
        id: ChannelId,
        _: &[u8],
        session: &mut server::Session,
    ) -> Result<(), Self::Error> {
        self.answer(id, session)?;
        if self.refuses == Refuses::Requests {
            return Ok(());
        }
        session.data(id, b"out".to_vec())?;
        session.extended_data(id, 1, b"err".to_vec())?;
        session.exit_status_request(id, 3)?;
        session.close(id)
    }

    async fn subsystem_request(
        &mut self,
        id: ChannelId,
        _: &str,
        session: &mut server::Session,
    ) -> Result<(), Self::Error> {
        self.answer(id, session)
    }

    /// What is typed says what the shell does.
    async fn data(
        &mut self,
        id: ChannelId,
        data: &[u8],
        session: &mut server::Session,
    ) -> Result<(), Self::Error> {
        match data {
            b"stderr" => session.extended_data(id, 1, b"oops".to_vec()),
            b"other" => session.extended_data(id, 7, b"odd".to_vec()),
            b"exit" => {
                session.exit_status_request(id, 7)?;
                session.close(id)
            }
            b"kill" => {
                session.exit_signal_request(id, Sig::TERM, false, "", "")?;
                session.close(id)
            }
            _ => session.data(id, data.to_vec()),
        }
    }
}

/// Answers every question with the number of the field, and counts the questions.
#[derive(Default)]
struct Answers(AtomicUsize);

impl AuthPrompter for Answers {
    fn prompt(&self, request: AuthPromptRequest) -> PromptFuture<'_> {
        self.0.fetch_add(1, Ordering::SeqCst);
        let n = request.fields.len();
        Box::pin(async move { Some((0..n).map(|i| SecretString::from(i.to_string())).collect()) })
    }
}

async fn connected(
    script: Script,
    config: SshConfig,
    prompter: Option<Arc<Answers>>,
) -> Result<Session, ConnectError> {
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
    tokio::spawn(async move {
        let mut config = server::Config::default();
        config.keys = vec![key];
        config.auth_rejection_time = Duration::ZERO;
        let (tcp, _) = listener.accept().await.unwrap();
        if let Ok(running) = server::run_stream(Arc::new(config), tcp, script).await {
            let _ = running.await;
        }
    });
    let target = ConnectTarget {
        host: Hostname::new("127.0.0.1").unwrap(),
        port,
        username: Username::new("tester").unwrap(),
        auth: vec![AuthMethod::password(SecretString::from("x"))],
        jump_chain: vec![],
    };
    let trust = TrustSnapshot::from_vault(vec![known]);
    let connecting = async {
        match &prompter {
            Some(p) => connect_interactive(&target, &trust, &config, p.as_ref()).await,
            None => connect(&target, &trust, &config).await,
        }
    };
    timeout(PATIENCE, connecting)
        .await
        .expect("connecting ends")
}

async fn plain(refuses: Refuses) -> Session {
    let script = Script {
        refuses,
        ..Script::default()
    };
    connected(script, SshConfig::default(), None).await.unwrap()
}

async fn next(shell: &mut Shell) -> Option<ShellEvent> {
    timeout(PATIENCE, shell.next_event())
        .await
        .expect("an event")
}

#[tokio::test]
async fn a_shell_tells_output_errors_and_the_exit_apart() {
    let session = plain(Refuses::Nothing).await;
    let mut shell = session.open_shell(PtyRequest::default()).await.unwrap();
    for (typed, event) in [
        (&b"hello"[..], ShellEvent::Data(b"hello".to_vec())),
        (b"stderr", ShellEvent::Stderr(b"oops".to_vec())),
        (b"other", ShellEvent::Data(b"odd".to_vec())),
        (b"exit", ShellEvent::Exit(7)),
    ] {
        shell.write(typed).await.unwrap();
        assert_eq!(next(&mut shell).await, Some(event));
    }
    assert_eq!(next(&mut shell).await, Some(ShellEvent::Closed));
    assert_eq!(next(&mut shell).await, None);
    // Nothing goes to a shell that is over, and nobody waits for it.
    assert!(matches!(shell.write(b"x").await, Err(SshError::Closed)));
    assert!(matches!(shell.resize(1, 1).await, Err(SshError::Closed)));
    assert!(matches!(shell.close().await, Err(SshError::Closed)));
}

#[tokio::test]
async fn a_shell_that_was_killed_is_over_and_not_a_lost_connection() {
    let session = plain(Refuses::Nothing).await;
    let mut shell = session.open_shell(PtyRequest::default()).await.unwrap();
    shell.write(b"kill").await.unwrap();
    assert_eq!(next(&mut shell).await, Some(ShellEvent::Exit(128 + 15)));
    assert_eq!(next(&mut shell).await, Some(ShellEvent::Closed));
}

#[tokio::test]
async fn the_server_hears_the_terminal_its_size_and_the_variables() {
    let script = Script::default();
    let seen = Arc::clone(&script.seen);
    let config = SshConfig {
        env: [("LANG".to_owned(), "de_DE.UTF-8".to_owned())].into(),
        ..SshConfig::default()
    };
    let session = connected(script, config, None).await.unwrap();
    let mut shell = session.open_shell(PtyRequest::default()).await.unwrap();
    shell.resize(120, 40).await.unwrap();
    shell.write(b"done").await.unwrap();
    assert_eq!(
        next(&mut shell).await,
        Some(ShellEvent::Data(b"done".to_vec()))
    );
    assert_eq!(
        *seen.lock().unwrap(),
        [
            "pty xterm-256color 80x24",
            "env LANG=de_DE.UTF-8",
            "size 120x40"
        ]
    );
    shell.close().await.unwrap();
    assert_eq!(next(&mut shell).await, Some(ShellEvent::Closed));
}

#[tokio::test]
async fn a_command_returns_both_outputs_and_its_exit_code() {
    let session = plain(Refuses::Nothing).await;
    let out = session.exec("anything").await.unwrap();
    assert_eq!(
        (&out.stdout[..], &out.stderr[..]),
        (&b"out"[..], &b"err"[..])
    );
    assert_eq!(out.exit_status, Some(3));
}

#[tokio::test]
async fn a_server_that_refuses_gives_an_error_each_time() {
    let session = plain(Refuses::Channels).await;
    assert!(session.open_shell(PtyRequest::default()).await.is_err());
    assert!(session.open_sftp_stream().await.is_err());
    assert!(session.exec("true").await.is_err());
    // Neither of these is answered by the test server, which refuses by default.
    assert!(session.open_direct_tcpip("db", 1, "a", 1).await.is_err());
    let forward = session
        .register_remote_forward("127.0.0.1", 8080, "127.0.0.1".into(), 1)
        .await;
    assert!(forward.is_err());
    assert!(
        session
            .cancel_remote_forward("127.0.0.1", 8080)
            .await
            .is_err()
    );
}

/// The channel opens, but what should run in it is refused. That used to look like a shell
/// that never prints anything.
#[tokio::test]
async fn a_refused_shell_says_so_and_ends() {
    let session = plain(Refuses::Requests).await;
    let mut shell = session.open_shell(PtyRequest::default()).await.unwrap();
    let mut said = String::new();
    let mut last = Vec::new();
    while let Some(event) = next(&mut shell).await {
        match event {
            ShellEvent::Stderr(text) => said.push_str(&String::from_utf8(text).unwrap()),
            other => last.push(other),
        }
    }
    assert!(said.contains("no terminal") && said.contains("refused to start a shell"));
    // With an exit it counts as ended, so nobody tries to reconnect.
    assert_eq!(last, [ShellEvent::Exit(1), ShellEvent::Closed]);
}

#[tokio::test]
async fn a_refused_command_or_file_service_fails_at_once() {
    let session = plain(Refuses::Requests).await;
    let command = timeout(PATIENCE, session.exec("anything")).await;
    let error = command.expect("an answer").unwrap_err().to_string();
    assert!(error.contains("refused"), "{error}");
    let files = timeout(PATIENCE, session.open_sftp_stream()).await;
    let error = files.expect("an answer").err().unwrap().to_string();
    assert!(error.contains("SFTP"), "{error}");
    let allowed = plain(Refuses::Nothing).await;
    assert!(allowed.open_sftp_stream().await.is_ok());
}

async fn questions(
    rounds: usize,
    fields: usize,
    ask: bool,
) -> (Result<Session, ConnectError>, usize, Vec<String>) {
    let script = Script {
        questions: Some(Questions { rounds, fields }),
        ..Script::default()
    };
    let seen = Arc::clone(&script.seen);
    let answers = Arc::new(Answers::default());
    let prompter = ask.then(|| Arc::clone(&answers));
    let result = connected(script, SshConfig::default(), prompter).await;
    let seen = seen.lock().unwrap().clone();
    (result, answers.0.load(Ordering::SeqCst), seen)
}

#[tokio::test]
async fn several_questions_are_asked_and_answered_in_order() {
    let (result, asked, seen) = questions(2, 2, true).await;
    assert!(result.is_ok());
    assert_eq!(asked, 2);
    assert_eq!(seen, ["0,1", "0,1"]);
}

#[tokio::test]
async fn a_server_that_only_tells_something_gets_its_reply_without_a_question() {
    let (result, asked, _) = questions(1, 0, true).await;
    assert!(result.is_ok());
    assert_eq!(asked, 0);
}

#[tokio::test]
async fn a_server_cannot_ask_forever_or_for_everything_at_once() {
    let (endless, asked, _) = questions(usize::MAX, 1, true).await;
    assert!(matches!(endless, Err(ConnectError::Protocol { .. })));
    assert!(asked < 50, "asked {asked} times");
    let (many, asked, _) = questions(1, 100, true).await;
    assert!(matches!(many, Err(ConnectError::Protocol { .. })));
    assert_eq!(asked, 0);
}

#[tokio::test]
async fn without_somebody_to_ask_a_question_is_a_failed_sign_in() {
    let (result, _, _) = questions(1, 1, false).await;
    let Err(error) = result else {
        panic!("signed in without an answer");
    };
    assert!(matches!(error, ConnectError::AuthFailed { .. }), "{error}");
}
