#![no_main]

use cebox_core::{
    Calc,
    coprocessor::{Coprocessor, disassemble_arm},
};
use libfuzzer_sys::fuzz_target;

const ROM_SIZE: usize = 0x40_0000;
const CERTIFICATE: [u8; 8] = [0x03, 0x3D, 0x05, 0x04, 0x31, 0x50, 0x04, 0x10];
const CERTIFICATE_START: usize = 0x3B_0001;
const IDLE_LOOP: [u8; 2] = [0x18, 0xFE];
const STACK_TOP: u32 = 0x2000_8000;
const CODE: u32 = 0x2100;
const VECTORS_BYTES: usize = 0x100;
const MAX_CODE: usize = 0x1000;
const RUN_CYCLES: u64 = 50_000;

fn python_calculator() -> Calc {
    let mut rom = vec![0xFF; ROM_SIZE];
    rom[..IDLE_LOOP.len()].copy_from_slice(&IDLE_LOOP);
    rom[CERTIFICATE_START..][..CERTIFICATE.len()].copy_from_slice(&CERTIFICATE);
    Calc::new(&rom).expect("a Python ROM loads")
}

fn as_firmware(code: &[u8]) -> Vec<u8> {
    let mut firmware = (CODE | 1).to_le_bytes().repeat(VECTORS_BYTES / 4);
    firmware[..4].copy_from_slice(&STACK_TOP.to_le_bytes());
    firmware.extend_from_slice(&code[..code.len().min(MAX_CODE)]);
    firmware
}

fn disassemble(data: &[u8]) {
    let half = |address: u32| {
        let at = address as usize;
        let byte = |at: usize| data.get(at).copied().unwrap_or(0);
        u16::from_le_bytes([byte(at), byte(at + 1)])
    };
    let mut address = 0;
    while (address as usize) < data.len().min(MAX_CODE) {
        address += u32::from(disassemble_arm(&half, address).length.max(2));
    }
}

fn talk_to_bootloader(data: &[u8]) {
    let mut chip = Coprocessor::new();
    for (index, byte) in data.iter().enumerate() {
        if index.is_multiple_of(usize::from(data[0]) + 1) {
            chip.select(false);
            chip.select(true);
        }
        chip.transfer(u32::from(*byte));
    }
}

fn run(image: &[u8]) {
    let mut calc = python_calculator();
    if calc.load_arm_firmware(image).is_err() {
        return;
    }
    calc.run_cycles(RUN_CYCLES);
    let saved = calc.save_state();
    let mut again = Calc::load_state(&saved).expect("a saved state loads");
    calc.run_cycles(RUN_CYCLES);
    again.run_cycles(RUN_CYCLES);
    assert!(calc.save_state() == again.save_state());
}

fuzz_target!(|data: &[u8]| {
    let Some((mode, data)) = data.split_first() else {
        return;
    };
    match mode % 4 {
        0 => talk_to_bootloader(data),
        1 => disassemble(data),
        2 => run(data),
        _ => run(&as_firmware(data)),
    }
});
