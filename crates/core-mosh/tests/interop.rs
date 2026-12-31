//! Talks to a stock `mosh-server` in the harness container. Skips without `HARNESS_*`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use core_domain::{Hostname, Port, Timestamp, Username};
use core_mosh::{BootstrapOptions, bootstrap_over_ssh, connect as mosh_connect};
use core_ssh::{
    AuthMethod, ConnectError, ConnectTarget, ShellEvent, SshConfig, TrustSnapshot, connect,
};
use secrecy::SecretString;
use tokio::sync::mpsc::Receiver;

/// Feed a terminal until it shows `text`.
async fn until(events: &mut Receiver<ShellEvent>, terminal: &mut vt100::Parser, text: &str) {
    let seen = tokio::time::timeout(Duration::from_secs(10), async {
        while !terminal.screen().contents().contains(text) {
            match events.recv().await {
                Some(ShellEvent::Data(bytes)) => terminal.process(&bytes),
                other => panic!("session ended early: {other:?}"),
            }
        }
    })
    .await;
    assert!(
        seen.is_ok(),
        "no {text:?} on screen:\n{}",
        terminal.screen().contents()
    );
}

#[tokio::test]
async fn a_stock_mosh_server_runs_a_full_session() {
    let Ok(host) = std::env::var("HARNESS_KEY_HOST") else {
        assert!(std::env::var("HARNESS_REQUIRED").ok().as_deref() != Some("1"));
        eprintln!("SKIPPED: HARNESS_KEY_HOST not set");
        return;
    };
    let key = std::env::var("HARNESS_KEY").unwrap_or_else(|_| "/harness/id_ed25519".into());
    let key = SecretString::from(std::fs::read_to_string(key).unwrap());
    let mut target = ConnectTarget {
        host: Hostname::new(host.clone()).unwrap(),
        port: Port::SSH,
        username: Username::new("tester").unwrap(),
        auth: vec![],
        jump_chain: vec![],
    };
    let config = SshConfig::default();
    let known = match connect(&target, &TrustSnapshot::empty(), &config).await {
        Err(ConnectError::HostKeyRejected(r)) => r
            .into_trusted_known_host(Timestamp::now())
            .unwrap()
            .unwrap(),
        other => panic!("expected an unknown host key, got {:?}", other.err()),
    };
    target.auth = vec![AuthMethod::private_key(key, None)];
    let session = connect(&target, &TrustSnapshot::from_vault(vec![known]), &config)
        .await
        .unwrap();

    let bootstrap = bootstrap_over_ssh(&session, &BootstrapOptions::default())
        .await
        .unwrap();
    let addr = tokio::net::lookup_host((host.as_str(), bootstrap.udp_port))
        .await
        .unwrap()
        .next()
        .unwrap();
    let (writer, mut events) = mosh_connect(addr, &bootstrap, 100, 30).await.unwrap();
    let size = |n| std::num::NonZeroU16::new(n).unwrap();
    let mut terminal = vt100::Parser::new(size(30), size(100), 0);

    // Fast typing, one key per message, arrives complete and in order.
    for key in b"stty size; echo sum=$((40+2))\r" {
        writer.write(&[*key]).await.unwrap();
    }
    until(&mut events, &mut terminal, "sum=42").await;
    until(&mut events, &mut terminal, "30 100").await;

    writer.resize(90, 20).await.unwrap();
    terminal.set_size(size(20), size(90));
    writer.write(b"clear; stty size\r").await.unwrap();
    until(&mut events, &mut terminal, "20 90").await;

    // Much more output than fits: the screen converges on the end of it.
    writer
        .write(b"seq 1 20000; echo fin=$((1+1))\r")
        .await
        .unwrap();
    until(&mut events, &mut terminal, "fin=2").await;
    assert!(terminal.screen().contents().contains("\n20000\n"));

    writer.write(b"exit\r").await.unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match events.recv().await {
                Some(ShellEvent::Exit(_)) => break true,
                Some(_) => {}
                None => break false,
            }
        }
    });
    assert!(
        ended
            .await
            .expect("the server's shutdown should end the session")
    );
}
