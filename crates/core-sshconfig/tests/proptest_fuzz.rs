use std::path::PathBuf;

use core_sshconfig::{ParseOptions, parse_bytes, parse_str};
use proptest::prelude::*;

proptest! {
    #[test]
    fn parse_bytes_never_panics(data in proptest::collection::vec(any::<u8>(), 0..4096)) {
        let opts = ParseOptions {
            home_dir: Some(PathBuf::from("/home/test")),
            local_user: Some("test".into()),
            ..ParseOptions::default()
        };
        let parsed = parse_bytes(&data, &opts);
        let result = parsed.resolve_all();
        let (_domain, _warnings) = result.to_domain();
    }

    #[test]
    fn parse_str_never_panics(s in ".*") {
        let opts = ParseOptions {
            home_dir: Some(PathBuf::from("/home/test")),
            local_user: Some("test".into()),
            ..ParseOptions::default()
        };
        let parsed = parse_str(&s, &opts);
        let result = parsed.resolve_all();
        let (_domain, _warnings) = result.to_domain();
    }

    #[test]
    fn structured_directives_never_panic(
        host in "[a-zA-Z0-9.*?!= \t\"-]{0,40}",
        hostname in "[a-zA-Z0-9.%:\\[\\]-]{0,40}",
        user in "[a-zA-Z0-9_@.-]{0,30}",
        port in "[0-9a-zA-Z-]{0,10}",
        jump in "[a-zA-Z0-9,@:\\[\\].-]{0,50}",
        ident in "[a-zA-Z0-9~/%._ \"-]{0,40}",
    ) {
        let cfg = format!(
            "Host {host}\n  HostName {hostname}\n  User {user}\n  Port {port}\n  ProxyJump {jump}\n  IdentityFile {ident}\n"
        );
        let opts = ParseOptions {
            home_dir: Some(PathBuf::from("/home/test")),
            local_user: Some("test".into()),
            ..ParseOptions::default()
        };
        let parsed = parse_str(&cfg, &opts);
        let result = parsed.resolve_all();
        let (_domain, _warnings) = result.to_domain();
    }
}
