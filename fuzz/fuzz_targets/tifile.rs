#![no_main]

use cebox_core::tifile;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(variables) = tifile::parse(data) {
        for variable in &variables {
            let _ = tifile::display_name(variable);
            let _ = tifile::type_name(variable.type_id);
        }
        let written = tifile::write(&variables, "fuzz");
        assert_eq!(tifile::parse(&written).ok(), Some(variables));
    }
});
