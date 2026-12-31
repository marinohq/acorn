#![no_main]

use core_domain::{Port, Timestamp};
use core_ssh::KnownHostsFile;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let kh = KnownHostsFile::parse(text);
        let _ = kh.matching("example.com", Port::SSH);
        if let Ok(alt) = Port::new(2222) {
            let _ = kh.matching("example.com", alt);
        }
        let _ = kh.to_domain_known_hosts(Timestamp(0));
    }
});
