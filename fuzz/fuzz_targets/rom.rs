#![no_main]

use cebox_core::{Calc, KEYS};
use libfuzzer_sys::fuzz_target;

const RUN_CYCLES: u64 = 200_000;
const KEY_CYCLES: u64 = 20_000;

fuzz_target!(|data: &[u8]| {
    let Ok(mut calc) = Calc::new(data) else {
        return;
    };
    calc.run_cycles(RUN_CYCLES);
    if let Some(&choice) = data.last() {
        let key = &KEYS[usize::from(choice) % KEYS.len()];
        calc.key(key.row, key.column, true);
        calc.run_cycles(KEY_CYCLES);
        calc.key(key.row, key.column, false);
        calc.run_cycles(KEY_CYCLES);
    }
    let _ = calc.screen_text();
    let _ = calc.vat();
});
