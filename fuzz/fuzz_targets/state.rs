#![no_main]

use std::sync::OnceLock;

use cebox_core::{Calc, RAM_SIZE};
use libfuzzer_sys::fuzz_target;

const ROM_SIZE: usize = 0x40_0000;
const PYTHON_CERTIFICATE: [u8; 8] = [0x03, 0x3D, 0x05, 0x04, 0x31, 0x50, 0x04, 0x10];
const CERTIFICATE_START: usize = 0x3B_0001;
const RUN_CYCLES: u64 = 20_000;
const PATCH_SIZE: usize = 6;
const FROM_START: u8 = 0;
const FROM_END: u8 = 1;
const AFTER_RAM: u8 = 2;
const REGION_MASK: u8 = 3;
const TRUNCATE_FLAG: u8 = 0x80;

fn base_state() -> &'static [u8] {
    static STATE: OnceLock<Vec<u8>> = OnceLock::new();
    STATE.get_or_init(|| {
        let mut rom = vec![0; ROM_SIZE];
        rom[CERTIFICATE_START..][..PYTHON_CERTIFICATE.len()].copy_from_slice(&PYTHON_CERTIFICATE);
        let mut calc = Calc::new(&rom).expect("a Python ROM loads");
        calc.run_cycles(RUN_CYCLES);
        calc.save_state()
    })
}

fn patched(data: &[u8]) -> Vec<u8> {
    let mut state = base_state().to_vec();
    let length = state.len();
    for patch in data.as_chunks::<PATCH_SIZE>().0 {
        let offset = u32::from_le_bytes([patch[1], patch[2], patch[3], patch[4]]) as usize;
        let near = offset & 0xFFFF;
        let at = match patch[0] & REGION_MASK {
            FROM_START => near,
            FROM_END => length - 1 - near.min(length - 1),
            AFTER_RAM => RAM_SIZE + near,
            _ => offset,
        } % length;
        if patch[0] & TRUNCATE_FLAG != 0 {
            state.truncate(at);
            break;
        }
        state[at] = patch[5];
    }
    state
}

fuzz_target!(|data: &[u8]| {
    let state = if data.starts_with(&base_state()[..8]) {
        data.to_vec()
    } else {
        patched(data)
    };
    if let Ok(mut calc) = Calc::load_state(&state) {
        calc.run_cycles(RUN_CYCLES);
        let saved = calc.save_state();
        assert!(Calc::load_state(&saved).is_ok());
    }
});
