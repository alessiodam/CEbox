#![no_main]

use cebox_core::flashfile;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = flashfile::is_flash_file(data);
    if let Ok(flash) = flashfile::parse(data) {
        let written = flashfile::write(&flash);
        assert_eq!(flashfile::parse(&written).ok(), Some(flash));
    }
});
