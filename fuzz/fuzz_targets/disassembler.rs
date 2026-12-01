#![no_main]

use cebox_core::disassembler::{Symbols, disassemble};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let symbols = Symbols::new();
    for adl in [false, true] {
        let mut address = 0u32;
        while (address as usize) < data.len() {
            let mut read = |at: u32| data.get(at as usize).copied().unwrap_or(0);
            let instruction = disassemble(&mut read, address, adl, &symbols);
            address += u32::from(instruction.length.max(1));
        }
    }
});
