//! Harness integration tests for `core-sftp`.
//!
//! Exercises real SFTP operations (canonicalize, mkdir, upload, list, download, rename,
//! chmod, remove) against the OpenSSH `proj-key` container. Skips when `HARNESS_*` is unset.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use core_domain::{Hostname, Port, Timestamp, Username};
use core_sftp::SftpClient;
use core_ssh::{
    AuthMethod, ConnectError, ConnectTarget, HostKeyDecision, SshConfig, TrustSnapshot, connect,
};
use secrecy::SecretString;

#[tokio::test]
async fn sftp_roundtrip_against_openssh_harness() {
    let Ok(key_host) = std::env::var("HARNESS_KEY_HOST") else {
        assert!(
            std::env::var("HARNESS_REQUIRED").ok().as_deref() != Some("1"),
            "HARNESS_REQUIRED=1 is set, but HARNESS_KEY_HOST is missing"
        );
        eprintln!("SKIPPED: HARNESS_KEY_HOST not set");
        return;
    };
    let key_path = PathBuf::from(
        std::env::var("HARNESS_KEY").unwrap_or_else(|_| "/harness/id_ed25519".into()),
    );
    let key_pem = SecretString::from(std::fs::read_to_string(&key_path).expect("read HARNESS_KEY"));
    let host = Hostname::new(key_host).expect("valid host");
    let username = Username::new("tester").expect("valid username");

    // Discover host key first.
    let probe = ConnectTarget {
        host: host.clone(),
        port: Port::SSH,
        username: username.clone(),
        auth: vec![],
        jump_chain: vec![],
    };
    let kh = match connect(&probe, &TrustSnapshot::empty(), &SshConfig::default())
        .await
        .expect_err("must require host-key confirmation")
    {
        ConnectError::HostKeyRejected(rej)
            if matches!(rej.decision, HostKeyDecision::Unknown { .. }) =>
        {
            rej.into_trusted_known_host(Timestamp::now())
                .expect("valid")
                .expect("unknown converts")
        }
        other => panic!("unexpected error: {other:?}"),
    };

    let target = ConnectTarget {
        host,
        port: Port::SSH,
        username,
        auth: vec![AuthMethod::private_key(key_pem, None)],
        jump_chain: vec![],
    };
    let session = connect(
        &target,
        &TrustSnapshot::from_vault(vec![kh]),
        &SshConfig::default(),
    )
    .await
    .expect("ssh connect");

    let sftp = SftpClient::open(&session).await.expect("open sftp");
    let home = sftp.canonicalize(".").await.expect("canonicalize");
    let test_dir = format!("{home}/acorn-sftp-it-{}", std::process::id());
    sftp.mkdir(&test_dir).await.expect("mkdir");

    let tmp = tempfile::tempdir().expect("tempdir");
    let local_src = tmp.path().join("upload.bin");
    let payload: Vec<u8> = (0..150_000u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(&local_src, &payload).expect("write local src");

    let remote_file = format!("{test_dir}/upload.bin");
    let cancel = Arc::new(AtomicBool::new(false));
    let mut progress_calls = 0usize;
    let uploaded = sftp
        .upload_file(&local_src, &remote_file, &cancel, |_done, _total| {
            progress_calls += 1;
        })
        .await
        .expect("upload_file");
    assert_eq!(uploaded, payload.len() as u64);
    assert!(progress_calls >= 2);

    let entries = sftp.list_dir(&test_dir).await.expect("list_dir");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "upload.bin");
    assert_eq!(entries[0].size, payload.len() as u64);

    let renamed = format!("{test_dir}/renamed.bin");
    sftp.rename(&remote_file, &renamed).await.expect("rename");
    sftp.chmod(&renamed, 0o600).await.expect("chmod");

    let local_dst = tmp.path().join("downloaded.bin");
    let downloaded = sftp
        .download_file(&renamed, &local_dst, &cancel, |_, _| {})
        .await
        .expect("download_file");
    assert_eq!(downloaded, payload.len() as u64);
    assert_eq!(std::fs::read(&local_dst).expect("read dst"), payload);

    sftp.remove_file(&renamed).await.expect("remove_file");

    // OpenSSH answers a taken name with a bare "failure".
    let mut put = Vec::new();
    for text in ["one", "two"] {
        let path = sftp.put_new(&test_dir, "note.txt", text.as_bytes()).await;
        put.push(path.expect("put_new"));
    }
    assert_eq!(
        put,
        [
            format!("{test_dir}/note.txt"),
            format!("{test_dir}/note (2).txt")
        ]
    );
    for entry in sftp.list_dir(&test_dir).await.expect("list_dir") {
        assert_eq!(entry.permissions & 0o777, 0o600, "{}", entry.name);
        sftp.remove_file(&entry.path).await.expect("remove_file");
    }
    assert!(sftp.put_new("/proc", "note.txt", b"x").await.is_err());

    // A folder goes up and comes back whole, and going up twice is not an error.
    let tree = tmp.path().join("tree");
    std::fs::create_dir_all(tree.join("a/b")).unwrap();
    std::fs::write(tree.join("top.txt"), "top").unwrap();
    std::fs::write(tree.join("a/b/deep.txt"), "deep!").unwrap();
    let remote_tree = format!("{test_dir}/tree");
    let mut last = 0;
    for _ in 0..2 {
        let sent = sftp
            .upload_path(&tree, &remote_tree, &cancel, |n, _| last = n)
            .await
            .expect("upload folder");
        assert_eq!((sent, last), (8, 8));
    }
    let back = tmp.path().join("back");
    sftp.download_path(&remote_tree, &back, &cancel, |_, _| {})
        .await
        .expect("download folder");
    assert_eq!(std::fs::read(back.join("a/b/deep.txt")).unwrap(), b"deep!");
    assert_eq!(std::fs::read(back.join("top.txt")).unwrap(), b"top");

    // From one connection to another. Both lead to the same machine here, the hardest case.
    let other = SftpClient::open(&session).await.expect("second sftp");
    let sh = async |script: &str| {
        let out = session.exec(script).await.unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    sh(&format!("chmod 700 '{remote_tree}/top.txt'")).await;
    let copied = format!("{test_dir}/copied");
    for _ in 0..2 {
        let mut seen = (0, None);
        let n = sftp
            .copy_path_to(&remote_tree, &other, &copied, &cancel, |n, total| {
                seen = (n, total);
            })
            .await
            .expect("copy folder, also over an existing one");
        assert_eq!((n, seen), (8, (8, Some(8))));
    }
    let list = sh(&format!(
        "cd '{copied}' && find . -type f | sort | tr '\\n' ' '"
    ))
    .await;
    assert_eq!(
        list, "./a/b/deep.txt ./top.txt",
        "nothing half-done is left"
    );
    assert_eq!(sh(&format!("stat -c %a '{copied}/top.txt'")).await, "700");
    let top = format!("{copied}/top.txt");
    sftp.copy_path_to(&top, &other, &top, &cancel, |_, _| {})
        .await
        .expect("onto itself");
    assert_eq!(sh(&format!("cat '{top}'")).await, "top");
    // A link stays one, and the file behind it is replaced with its permissions.
    sh(&format!(
        "cd '{copied}' && chmod 640 top.txt && ln -s top.txt link && mkdir shut && echo old >shut/f && chmod 500 shut"
    ))
    .await;
    let small = tmp.path().join("small");
    std::fs::write(&small, "new").unwrap();
    for name in ["link", "shut/f"] {
        sftp.upload_file(&small, &format!("{copied}/{name}"), &cancel, |_, _| {})
            .await
            .expect("replace a file");
    }
    assert_eq!(
        sh(&format!(
            "cd '{copied}' && cat link shut/f top.txt && stat -c ' %F %a' link top.txt | tr '\\n' ' ' && ls -A shut && chmod 700 shut && rm -r shut link"
        ))
        .await,
        "newnewnew symbolic link 777  regular file 640 f"
    );
    let inside = format!("{copied}/inside");
    sftp.copy_path_to(&copied, &other, &inside, &cancel, |_, _| {})
        .await
        .expect("a folder into itself ends");
    assert_eq!(sh(&format!("find '{inside}' -type f | wc -l")).await, "2");
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    let stopped = sftp
        .copy_path_to(&top, &other, &format!("{test_dir}/no"), &cancel, |_, _| {})
        .await;
    assert!(matches!(stopped, Err(core_sftp::SftpError::Cancelled)));
    assert_eq!(
        sh(&format!("ls -A '{test_dir}' | tr '\\n' ' '")).await,
        "copied tree"
    );
    other.close().await.expect("close second sftp");
    session
        .exec(&format!("rm -rf '{remote_tree}' '{copied}'"))
        .await
        .unwrap();
    sftp.remove_dir(&test_dir).await.expect("remove_dir");
    sftp.close().await.expect("close sftp");
    session.disconnect().await.expect("disconnect");
}
