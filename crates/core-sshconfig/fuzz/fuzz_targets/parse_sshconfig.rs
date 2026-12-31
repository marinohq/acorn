#![no_main]

use std::path::PathBuf;

use core_sshconfig::{ParseOptions, parse_bytes};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let opts = ParseOptions {
        home_dir: Some(PathBuf::from("/home/fuzz")),
        local_user: Some("fuzz".into()),
        ..ParseOptions::default()
    };
    let parsed = parse_bytes(data, &opts);
    let result = parsed.resolve_all();
    let _ = result.to_domain();
});
