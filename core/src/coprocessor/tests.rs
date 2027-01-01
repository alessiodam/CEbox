use super::*;
use crate::debug::AccessMask;

const CODE: u32 = APPLICATION_START + 0x100;
const STACK: u32 = RAM_START + RAM_BYTES as u32;

fn with_vectors(program: &[u16], vectors: &[(u32, u32)]) -> Coprocessor {
    let mut image = vec![0xFF; 0x100 + program.len() * 2];
    image[..4].copy_from_slice(&STACK.to_le_bytes());
    image[4..8].copy_from_slice(&(CODE | 1).to_le_bytes());
    for (exception, handler) in vectors {
        image[*exception as usize * 4..][..4].copy_from_slice(&(handler | 1).to_le_bytes());
    }
    for (index, opcode) in program.iter().enumerate() {
        image[0x100 + index * 2..][..2].copy_from_slice(&opcode.to_le_bytes());
    }
    let mut coprocessor = Coprocessor::new();
    coprocessor.install(&image).unwrap();
    coprocessor
}

fn run(program: &[u16], instructions: u64) -> Coprocessor {
    let mut coprocessor = with_vectors(program, &[]);
    coprocessor.debug.steps_left = Some(instructions);
    assert_eq!(coprocessor.run_to(1_000_000), Some(ArmStop::Step));
    coprocessor
}

#[test]
fn arithmetic_sets_the_flags() {
    let chip = run(&[0x2000, 0x3801, 0x2101, 0x1840, 0x4188], 5);
    assert_eq!(chip.cpu.r[0], u32::MAX);
    assert!(!chip.cpu.carry && chip.cpu.negative && !chip.cpu.zero);
    let chip = run(&[0x2001, 0x07C0, 0x1E41], 3);
    assert_eq!(chip.cpu.r[1], 0x7FFF_FFFF);
    assert!(chip.cpu.overflow && chip.cpu.carry);
}

#[test]
fn push_call_and_pop_return_restore_the_stack() {
    let program = [0x2407, 0xF000, 0xF801, 0xE7FE, 0xB510, 0x2400, 0xBD10];
    let chip = run(&program, 6);
    assert_eq!(chip.cpu.r[4], 7);
    assert_eq!(chip.cpu.pc, CODE + 6);
    assert_eq!(chip.cpu.sp(), STACK);
    assert!(chip.debug.frames.is_empty());
}

#[test]
fn instruction_timing_follows_the_manual() {
    let chip = run(&[0x2000, 0xB403, 0xBC03, 0xE7FD], 4);
    let cycles: Vec<u64> = chip.debug.history().iter().map(|entry| entry.1).collect();
    assert_eq!(cycles, [1, 3, 3, 2]);
}

#[test]
fn supervisor_call_enters_and_leaves_its_handler() {
    let program = [0x2001, 0xDF00, 0x3001, 0xE7FE, 0x200A, 0x9000, 0x4770];
    let mut chip = with_vectors(&program, &[(11, CODE + 8)]);
    chip.debug.steps_left = Some(6);
    chip.run_to(1_000_000);
    assert_eq!(chip.cpu.r[0], 11);
    assert_eq!(chip.cpu.exception, 0);
    assert_eq!(chip.cpu.sp(), STACK);
}

#[test]
fn faults_without_a_handler_lock_up() {
    let mut chip = with_vectors(&[0xDE00], &[]);
    chip.run_to(1000);
    assert_eq!(chip.mode(), ArmMode::LockedUp);
    assert_eq!(chip.cycles, 1000);
    assert_eq!(chip.monitor.faults, 2);
    assert_eq!(
        chip.monitor.last_fault.map(|fault| fault.kind),
        Some(FaultKind::Bus(u32::MAX - 1))
    );
}

#[test]
fn systick_interrupts_wake_a_sleeping_processor() {
    let program = [
        0x4804, 0x2164, 0x6041, 0x2107, 0x6001, 0xBF30, 0x3201, 0xE7FC, 0x3301, 0x4770, 0xE010,
        0xE000,
    ];
    let mut chip = with_vectors(&program, &[(15, CODE + 16)]);
    chip.run_to(1050);
    assert_eq!(chip.cpu.r[3], 0);
    assert!((9..=11).contains(&chip.cpu.r[2]), "{}", chip.cpu.r[2]);
}

#[test]
fn breakpoints_and_watchpoints_stop_the_processor() {
    let program = [0x2005, 0x4901, 0x6008, 0xE7FE, 0x0010, 0x2000];
    let mut chip = with_vectors(&program, &[]);
    let code = chip
        .debug
        .add_breakpoint(CODE + 2, CODE + 2, AccessMask::EXECUTE);
    let address = RAM_START + 0x10;
    let mask = AccessMask {
        write: true,
        ..AccessMask::default()
    };
    let data = chip.debug.add_breakpoint(address, address + 3, mask);
    let stop = chip.run_to(1000);
    assert_eq!(
        stop,
        Some(ArmStop::Breakpoint {
            id: code,
            address: CODE + 2
        })
    );
    chip.debug.resume_from(chip.cpu.pc);
    assert!(
        matches!(chip.run_to(1000), Some(ArmStop::Watchpoint { id, value: 5, .. }) if id == data)
    );
    assert_eq!(chip.ram[0x10], 5);
}

#[test]
fn the_stay_word_keeps_the_chip_in_the_bootloader_once() {
    let mut chip = with_vectors(&[0xE7FE], &[]);
    assert_eq!(chip.mode(), ArmMode::Running);
    chip.ram[STAY_WORD_OFFSET..].copy_from_slice(&STAY_MAGIC.to_le_bytes());
    chip.reset(ResetCause::External);
    assert_eq!(chip.mode(), ArmMode::Bootloader);
    chip.reset(ResetCause::External);
    assert_eq!(chip.mode(), ArmMode::Running);
}

#[test]
fn random_programs_never_panic_and_states_round_trip() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    for _ in 0..200 {
        let program: Vec<u16> = (0..256)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                seed as u16
            })
            .collect();
        let mut chip = with_vectors(&program, &[(3, CODE + 64), (11, CODE + 128)]);
        for (index, register) in chip.cpu.r.iter_mut().enumerate() {
            let bases = [
                0x2000_0000,
                0x4000_0400,
                0x4200_0800,
                0xE000_E100,
                0x4100_4000,
            ];
            *register = bases[index % bases.len()];
        }
        chip.select(true);
        chip.run_to(5_000);
        let mut writer = Writer::new();
        chip.save(&mut writer);
        let bytes = writer.finish();
        let mut copy = Coprocessor::new();
        copy.load(&mut Reader::new(&bytes).unwrap()).unwrap();
        for target in [6_000, 20_000] {
            for chip in [&mut chip, &mut copy] {
                chip.next_frame();
                chip.transfer(0x5A);
                chip.serial_receive(0x14);
                chip.run_to(target);
            }
        }
        assert_eq!(chip.cpu.pc, copy.cpu.pc);
        assert_eq!(chip.cycles, copy.cycles);
        assert_eq!(chip.ram, copy.ram);
    }
}
