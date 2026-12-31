#![no_main]

use core_domain::read_message;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        for server in read_message(text) {
            assert!(!format!("{server:?}").is_empty());
        }
    }
});
