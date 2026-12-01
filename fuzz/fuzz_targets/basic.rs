#![no_main]

use cebox_core::basic;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = basic::is_compiled(data);
    let text = basic::detokenize(data);
    let _ = basic::tokenize(&text);
    let _ = basic::reformat(&text);
    if let Ok(source) = std::str::from_utf8(data) {
        if let Ok(tokens) = basic::tokenize(source) {
            let _ = basic::detokenize(&tokens);
        }
        let _ = basic::reformat(source);
    }
});
