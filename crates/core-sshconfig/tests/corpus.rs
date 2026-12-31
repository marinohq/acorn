use std::path::{Path, PathBuf};

use core_sshconfig::{
    ImportError, JumpSpec, MemoryFs, ParseOptions, StdConfigFs, WarningKind, default_config_path,
    load, parse_bytes, parse_str,
};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

fn default_opts() -> ParseOptions {
    ParseOptions {
        home_dir: Some(PathBuf::from("/home/alice")),
        ssh_dir: Some(fixtures_dir()),
        local_user: Some("alice".into()),
        ..ParseOptions::default()
    }
}

#[test]
fn default_config_path_joins_ssh_config() {
    assert_eq!(
        default_config_path(Path::new("/home/alice")),
        PathBuf::from("/home/alice/.ssh/config")
    );
}

#[test]
fn fixture_wildcards_and_defaults() {
    let path = fixtures_dir().join("wildcards_defaults.conf");
    let opts = default_opts();
    let parsed = match load(&path, &StdConfigFs, &opts) {
        Ok(p) => p,
        Err(e) => panic!("failed to load fixture: {e}"),
    };
    let result = parsed.resolve_all();

    // Concrete aliases in order of first appearance: web-1, web-2, db.prod
    let aliases: Vec<&str> = result.hosts.iter().map(|h| h.alias.as_str()).collect();
    assert_eq!(aliases, vec!["web-1", "web-2", "db.prod"]);

    // web-1: matches `Host web-1 web-2`, second `Host web-1`, and `Host *`
    let web1 = &result.hosts[0];
    assert_eq!(web1.hostname, "web-1.prod.example.com");
    assert_eq!(web1.user.as_deref(), Some("webadmin"));
    assert_eq!(web1.port, 2201);
    assert_eq!(
        web1.identity_files,
        vec![
            PathBuf::from("/home/alice/.ssh/id_web"),
            PathBuf::from("/home/alice/.ssh/id_ed25519"),
        ]
    );
    assert_eq!(web1.source, (path.clone(), 4));

    // web-2: matches `Host web-1 web-2` and `Host *`
    let web2 = &result.hosts[1];
    assert_eq!(web2.hostname, "web-2.prod.example.com");
    assert_eq!(web2.user.as_deref(), Some("fallback"));
    assert_eq!(web2.port, 2200);
    assert_eq!(
        web2.identity_files,
        vec![
            PathBuf::from("/home/alice/.ssh/id_web"),
            PathBuf::from("/home/alice/.ssh/id_ed25519"),
        ]
    );
    assert_eq!(web2.source, (path.clone(), 4));

    // db.prod: matches `Host db.prod` and `Host *`, EXCLUDED from `Host *.prod !db.prod`
    let db = &result.hosts[2];
    assert_eq!(db.hostname, "10.20.30.40");
    assert_eq!(db.user.as_deref(), Some("fallback"));
    assert_eq!(db.port, 5432);
    assert_eq!(
        db.identity_files,
        vec![
            PathBuf::from("/home/alice/.ssh/id_ed25519"),
            PathBuf::from("/home/alice/.ssh/id_web"),
        ]
    );

    // Unsupported directives: ServerAliveInterval (line 2) and ForwardAgent (line 28)
    assert_eq!(result.warnings.len(), 2);
    assert_eq!(
        result.warnings[0].kind,
        WarningKind::UnsupportedDirective {
            keyword: "ServerAliveInterval".into()
        }
    );
    assert_eq!(result.warnings[0].line, 2);
    assert_eq!(
        result.warnings[1].kind,
        WarningKind::UnsupportedDirective {
            keyword: "ForwardAgent".into()
        }
    );
    assert_eq!(result.warnings[1].line, 28);
}

#[test]
fn fixture_include_with_glob() {
    let path = fixtures_dir().join("include_main.conf");
    let opts = default_opts();
    let parsed = match load(&path, &StdConfigFs, &opts) {
        Ok(p) => p,
        Err(e) => panic!("failed to load fixture: {e}"),
    };
    let result = parsed.resolve_all();

    let aliases: Vec<&str> = result.hosts.iter().map(|h| h.alias.as_str()).collect();
    assert_eq!(aliases, vec!["prod-api", "staging-api", "local-dev"]);

    assert_eq!(result.hosts[0].hostname, "api.prod.example.com");
    assert_eq!(result.hosts[0].user.as_deref(), Some("prod-ops"));
    assert_eq!(result.hosts[0].port, 2222);

    // staging-api inherits User and Port from Host * in include_main.conf
    assert_eq!(result.hosts[1].hostname, "api.staging.example.com");
    assert_eq!(result.hosts[1].user.as_deref(), Some("default-user"));
    assert_eq!(result.hosts[1].port, 22);

    assert_eq!(result.hosts[2].hostname, "127.0.0.1");
    assert_eq!(result.hosts[2].user.as_deref(), Some("dev"));
    assert_eq!(result.hosts[2].port, 2222);

    assert!(result.warnings.is_empty());
}

#[test]
fn fixture_include_cycle_detected() {
    let path = fixtures_dir().join("cycle_a.conf");
    let opts = default_opts();
    let parsed = match load(&path, &StdConfigFs, &opts) {
        Ok(p) => p,
        Err(e) => panic!("failed to load fixture: {e}"),
    };
    let result = parsed.resolve_all();

    let aliases: Vec<&str> = result.hosts.iter().map(|h| h.alias.as_str()).collect();
    assert_eq!(aliases, vec!["from-b", "from-a"]);

    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::IncludeCycle),
        "expected IncludeCycle warning, got {:?}",
        result.warnings
    );
}

#[test]
fn fixture_match_block_skipped_with_single_warning_per_block() {
    let path = fixtures_dir().join("match_block.conf");
    let opts = default_opts();
    let parsed = match load(&path, &StdConfigFs, &opts) {
        Ok(p) => p,
        Err(e) => panic!("failed to load fixture: {e}"),
    };
    let result = parsed.resolve_all();

    let aliases: Vec<&str> = result.hosts.iter().map(|h| h.alias.as_str()).collect();
    assert_eq!(aliases, vec!["alpha", "beta"]);
    assert_eq!(result.hosts[0].user.as_deref(), Some("alice"));
    assert_eq!(result.hosts[1].hostname, "10.0.0.2");
    assert_eq!(result.hosts[1].user, None);
    assert_eq!(result.hosts[1].port, 22);

    // Expected warnings:
    // 1. LocalForward on line 4
    // 2. Match block on line 6 (skipped entirely: no warning for ProxyCommand or Include inside it)
    // 3. Match block on line 12
    // 4. ProxyCommand on line 17
    assert_eq!(result.warnings.len(), 4, "warnings: {:?}", result.warnings);
    assert_eq!(
        result.warnings[0].kind,
        WarningKind::UnsupportedDirective {
            keyword: "LocalForward".into()
        }
    );
    assert_eq!(result.warnings[1].kind, WarningKind::UnsupportedMatchBlock);
    assert_eq!(result.warnings[1].line, 6);
    assert_eq!(result.warnings[2].kind, WarningKind::UnsupportedMatchBlock);
    assert_eq!(result.warnings[2].line, 12);
    assert_eq!(
        result.warnings[3].kind,
        WarningKind::UnsupportedDirective {
            keyword: "ProxyCommand".into()
        }
    );
    assert_eq!(result.warnings[3].line, 17);
}

#[test]
fn fixture_quoted_and_equals_syntax() {
    let path = fixtures_dir().join("quoted_and_equals.conf");
    let opts = default_opts();
    let parsed = match load(&path, &StdConfigFs, &opts) {
        Ok(p) => p,
        Err(e) => panic!("failed to load fixture: {e}"),
    };
    let result = parsed.resolve_all();

    assert_eq!(result.hosts.len(), 2);
    assert!(result.warnings.is_empty());

    let q = &result.hosts[0];
    assert_eq!(q.alias, "quoted-host");
    assert_eq!(q.hostname, "10.0.5.5");
    assert_eq!(q.user.as_deref(), Some("alice"));
    assert_eq!(q.port, 2222);
    assert_eq!(
        q.identity_files,
        vec![
            PathBuf::from("/home/alice/my keys/id ed25519"),
            PathBuf::from("/opt/ssh/shared key"),
        ]
    );
    assert_eq!(
        q.proxy_jump,
        vec![JumpSpec {
            user: Some("ops".into()),
            host: "bastion.example.com".into(),
            port: Some(2200),
        }]
    );

    let t = &result.hosts[1];
    assert_eq!(t.alias, "tab-host");
    assert_eq!(t.hostname, "tab.example.com");
    assert_eq!(t.user.as_deref(), Some("bob"));
    assert_eq!(t.port, 2202);
}

#[test]
fn fixture_crlf_line_endings() {
    let path = fixtures_dir().join("crlf.conf");
    let opts = default_opts();
    let parsed = match load(&path, &StdConfigFs, &opts) {
        Ok(p) => p,
        Err(e) => panic!("failed to load fixture: {e}"),
    };
    let result = parsed.resolve_all();

    assert_eq!(result.hosts.len(), 1);
    assert!(result.warnings.is_empty());
    let h = &result.hosts[0];
    assert_eq!(h.alias, "win-box");
    assert_eq!(h.hostname, "192.168.1.50");
    assert_eq!(h.user.as_deref(), Some("winuser"));
    assert_eq!(h.port, 2222);
    assert_eq!(
        h.identity_files,
        vec![PathBuf::from("/home/alice/.ssh/id_win")]
    );
}

#[test]
fn fixture_proxyjump_chains_and_none_override() {
    let path = fixtures_dir().join("proxyjump_chains.conf");
    let opts = default_opts();
    let parsed = match load(&path, &StdConfigFs, &opts) {
        Ok(p) => p,
        Err(e) => panic!("failed to load fixture: {e}"),
    };
    let result = parsed.resolve_all();

    assert_eq!(result.hosts.len(), 4);
    assert!(result.warnings.is_empty());

    // bastion explicitly sets ProxyJump none, overriding Host *
    assert_eq!(result.hosts[0].alias, "bastion");
    assert!(result.hosts[0].proxy_jump.is_empty());

    // app-internal has 3-hop chain including IPv6
    assert_eq!(result.hosts[1].alias, "app-internal");
    assert_eq!(
        result.hosts[1].proxy_jump,
        vec![
            JumpSpec {
                user: None,
                host: "bastion".into(),
                port: None,
            },
            JumpSpec {
                user: Some("ops".into()),
                host: "mid.example.com".into(),
                port: Some(2222),
            },
            JumpSpec {
                user: Some("admin".into()),
                host: "2001:db8::5".into(),
                port: Some(2200),
            },
        ]
    );

    // v6-jump has bracketed + bare IPv6
    assert_eq!(result.hosts[2].alias, "v6-jump");
    assert_eq!(
        result.hosts[2].proxy_jump,
        vec![
            JumpSpec {
                user: None,
                host: "::1".into(),
                port: Some(2222),
            },
            JumpSpec {
                user: None,
                host: "2001:db8::9".into(),
                port: None,
            },
        ]
    );

    // inherited-jump inherits ProxyJump bastion from Host *
    assert_eq!(result.hosts[3].alias, "inherited-jump");
    assert_eq!(
        result.hosts[3].proxy_jump,
        vec![JumpSpec {
            user: None,
            host: "bastion".into(),
            port: None,
        }]
    );
}

#[test]
fn fixture_ipv6_and_comments() {
    let path = fixtures_dir().join("ipv6_and_comments.conf");
    let opts = default_opts();
    let parsed = match load(&path, &StdConfigFs, &opts) {
        Ok(p) => p,
        Err(e) => panic!("failed to load fixture: {e}"),
    };
    let result = parsed.resolve_all();

    assert_eq!(result.hosts.len(), 3);
    assert!(result.warnings.is_empty());

    let (domain_hosts, domain_warnings) = result.to_domain();
    assert!(domain_warnings.is_empty());
    assert_eq!(domain_hosts.len(), 3);
    assert_eq!(
        domain_hosts[0].host.hostname.as_str(),
        "2001:db8:85a3::8a2e:370:7334"
    );
    assert_eq!(domain_hosts[1].host.hostname.as_str(), "[fe80::1%eth0]");
    assert_eq!(domain_hosts[2].host.hostname.as_str(), "::1");
}

#[test]
fn fixture_invalid_domain_entries_become_warnings() {
    let path = fixtures_dir().join("invalid_domain.conf");
    let opts = default_opts();
    let parsed = match load(&path, &StdConfigFs, &opts) {
        Ok(p) => p,
        Err(e) => panic!("failed to load fixture: {e}"),
    };
    let result = parsed.resolve_all();
    assert_eq!(result.hosts.len(), 4);

    let (domain_hosts, domain_warnings) = result.to_domain();
    assert_eq!(domain_hosts.len(), 1);
    assert_eq!(domain_hosts[0].host.label.as_str(), "good-host");
    assert_eq!(domain_hosts[0].host.hostname.as_str(), "good.example.com");
    assert_eq!(
        domain_hosts[0].host.username.as_ref().map(|u| u.as_str()),
        Some("alice")
    );

    assert_eq!(domain_warnings.len(), 3);
    for w in &domain_warnings {
        assert!(matches!(w.kind, WarningKind::InvalidDomainHost { .. }));
    }
}

#[test]
fn non_utf8_lines_warn_and_skip_without_panicking() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"Host good\n");
    bytes.extend_from_slice(b"    HostName good.example.com\n");
    bytes.extend_from_slice(b"    User \xff\xfe\xfd\n");
    bytes.extend_from_slice(b"    Port 2222\n");

    let parsed = parse_bytes(&bytes, &ParseOptions::default());
    let result = parsed.resolve_all();

    assert_eq!(result.hosts.len(), 1);
    assert_eq!(result.hosts[0].hostname, "good.example.com");
    assert_eq!(result.hosts[0].port, 2222);
    assert_eq!(result.hosts[0].user, None);
    assert_eq!(result.warnings.len(), 1);
    assert_eq!(result.warnings[0].kind, WarningKind::InvalidUtf8);
    assert_eq!(result.warnings[0].line, 3);
}

#[test]
fn bounds_enforce_max_file_bytes_and_max_lines() {
    let opts = ParseOptions {
        max_file_bytes: 32,
        ..ParseOptions::default()
    };
    let big = "Host a\n    HostName a.example.com\n    Port 2222\n";
    let result = parse_str(big, &opts).resolve_all();
    assert!(result.hosts.is_empty());
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::FileTooLarge)
    );

    let opts = ParseOptions {
        max_lines: 3,
        ..ParseOptions::default()
    };
    let many =
        "Host a\n    HostName a.example.com\n    Port 2222\nHost b\n    HostName b.example.com\n";
    let result = parse_str(many, &opts).resolve_all();
    assert_eq!(result.hosts.len(), 1);
    assert_eq!(result.hosts[0].alias, "a");
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::LineLimitExceeded)
    );
}

#[test]
fn memory_fs_enforces_include_depth_and_total_file_limits() {
    let mut fs = MemoryFs::new();
    // Chain of 5 includes with max_include_depth = 2
    fs.insert("/home/alice/.ssh/config", "Include f1.conf\nHost root\n");
    fs.insert("/home/alice/.ssh/f1.conf", "Include f2.conf\nHost h1\n");
    fs.insert("/home/alice/.ssh/f2.conf", "Include f3.conf\nHost h2\n");
    fs.insert("/home/alice/.ssh/f3.conf", "Host h3\n");

    let opts = ParseOptions {
        home_dir: Some(PathBuf::from("/home/alice")),
        max_include_depth: 2,
        ..ParseOptions::default()
    };
    let parsed = match load(Path::new("/home/alice/.ssh/config"), &fs, &opts) {
        Ok(p) => p,
        Err(e) => panic!("unexpected error: {e}"),
    };
    let result = parsed.resolve_all();
    let aliases: Vec<&str> = result.hosts.iter().map(|h| h.alias.as_str()).collect();
    assert_eq!(aliases, vec!["h2", "h1", "root"]);
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::IncludeDepthExceeded)
    );

    // Total file limit = 2
    let opts = ParseOptions {
        home_dir: Some(PathBuf::from("/home/alice")),
        max_files: 2,
        ..ParseOptions::default()
    };
    let parsed = match load(Path::new("/home/alice/.ssh/config"), &fs, &opts) {
        Ok(p) => p,
        Err(e) => panic!("unexpected error: {e}"),
    };
    let result = parsed.resolve_all();
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::FileLimitExceeded)
    );
}

#[test]
fn missing_root_config_returns_io_error() {
    let fs = MemoryFs::new();
    let err = load(
        Path::new("/home/alice/.ssh/config"),
        &fs,
        &ParseOptions::default(),
    );
    assert!(matches!(err, Err(ImportError::Io { .. })));
}

#[test]
fn identity_file_token_expansion() {
    let cfg = r#"
Host app
    HostName app.prod.example.com
    User deploy
    Port 2222
    IdentityFile %d/.ssh/%u_%r_%h_%p_%%_key
"#;
    let opts = ParseOptions {
        home_dir: Some(PathBuf::from("/home/alice")),
        local_user: Some("alice".into()),
        ..ParseOptions::default()
    };
    let result = parse_str(cfg, &opts).resolve_all();
    assert_eq!(result.hosts.len(), 1);
    assert_eq!(
        result.hosts[0].identity_files,
        vec![PathBuf::from(
            "/home/alice/.ssh/alice_deploy_app.prod.example.com_2222_%_key"
        )]
    );
}

#[test]
fn conditional_include_inside_host_block() {
    let mut fs = MemoryFs::new();
    fs.insert(
        "/home/alice/.ssh/config",
        "Host *.prod\n    Include prod_extra.conf\n\nHost web.prod\n    HostName 10.0.0.1\n\nHost web.dev\n    HostName 10.0.0.2\n",
    );
    fs.insert(
        "/home/alice/.ssh/prod_extra.conf",
        "User prod-user\nPort 2222\n",
    );

    let opts = ParseOptions {
        home_dir: Some(PathBuf::from("/home/alice")),
        ..ParseOptions::default()
    };
    let parsed = match load(Path::new("/home/alice/.ssh/config"), &fs, &opts) {
        Ok(p) => p,
        Err(e) => panic!("unexpected error: {e}"),
    };
    let result = parsed.resolve_all();
    assert_eq!(result.hosts.len(), 2);
    assert_eq!(result.hosts[0].alias, "web.prod");
    assert_eq!(result.hosts[0].user.as_deref(), Some("prod-user"));
    assert_eq!(result.hosts[0].port, 2222);

    assert_eq!(result.hosts[1].alias, "web.dev");
    assert_eq!(result.hosts[1].user, None);
    assert_eq!(result.hosts[1].port, 22);
}

#[test]
fn warnings_never_leak_directive_values_or_secrets() {
    let secret_token = "SUPER_SECRET_TOKEN_XYZ_987654";
    let cfg = format!(
        "Host secret-host\n    HostName 10.0.0.1\n    ProxyCommand ssh -o SendEnv={secret_token} jump\n    Port {secret_token}\n    ProxyJump {secret_token}:0\n"
    );
    let result = parse_str(&cfg, &ParseOptions::default()).resolve_all();
    assert_eq!(result.warnings.len(), 3);
    for w in &result.warnings {
        let rendered = format!("{w:?}");
        assert!(
            !rendered.contains(secret_token),
            "warning leaked value: {rendered}"
        );
    }
}

#[test]
fn hostname_defaults_to_alias_when_omitted() {
    let cfg = "Host db.internal\n    User postgres\n";
    let result = parse_str(cfg, &ParseOptions::default()).resolve_all();
    assert_eq!(result.hosts.len(), 1);
    assert_eq!(result.hosts[0].alias, "db.internal");
    assert_eq!(result.hosts[0].hostname, "db.internal");
    assert_eq!(result.hosts[0].user.as_deref(), Some("postgres"));
    assert_eq!(result.hosts[0].port, 22);
}

#[test]
fn warnings_read_as_plain_sentences_with_file_and_line() {
    let parsed = parse_str(
        "Host a\n  HostName a.example\n  Ciphers aes128-ctr\nMatch all\n",
        &ParseOptions::default(),
    );
    let lines: Vec<String> = parsed
        .resolve_all()
        .warnings
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        lines,
        [
            "<memory>:3: Ciphers is not supported",
            "<memory>:4: Match blocks are not supported"
        ]
    );
}
