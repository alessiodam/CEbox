use crate::{
    arm_link::UNITS_PER_CYCLE,
    calc::Calc,
    coprocessor::{ArmMode, ArmStop, CLOCK_RATE},
    debug::{AccessMask, Expression, RunLimit, StopReason},
    disassembler::Symbols,
    schedule::Event,
};

const CERTIFICATE: [u8; 8] = [0x03, 0x3D, 0x05, 0x04, 0x31, 0x50, 0x04, 0x10];
const CERTIFICATE_START: usize = 0x3B_0001;
const COUNTING_FIRMWARE: [u16; 6] = [0x2000, 0x4902, 0x3001, 0x6008, 0xE7FC, 0xBF00];
const COUNTER: u32 = 0x2000_0100;
const CODE: u32 = 0x2100;
const WRITES: AccessMask = AccessMask {
    read: false,
    write: true,
    execute: false,
};

fn python_calc() -> Calc {
    let mut rom = vec![0xFF; 0x40_0000];
    rom[..2].copy_from_slice(&[0x18, 0xFE]);
    rom[CERTIFICATE_START..][..CERTIFICATE.len()].copy_from_slice(&CERTIFICATE);
    Calc::new(&rom).unwrap()
}

fn firmware() -> Vec<u8> {
    let mut image = vec![0xFF; 0x100];
    image[..4].copy_from_slice(&0x2000_8000u32.to_le_bytes());
    image[4..8].copy_from_slice(&(CODE | 1).to_le_bytes());
    for opcode in COUNTING_FIRMWARE {
        image.extend_from_slice(&opcode.to_le_bytes());
    }
    image.extend_from_slice(&COUNTER.to_le_bytes());
    image
}

fn expression(text: &str) -> Expression {
    Expression::parse(text, &Symbols::new()).unwrap()
}

fn running_calc() -> Calc {
    let mut calc = python_calc();
    calc.load_arm_firmware(&firmware()).unwrap();
    calc
}

#[test]
fn only_the_python_edition_has_a_coprocessor() {
    assert!(Calc::new(&[0x18, 0xFE]).unwrap().coprocessor.is_none());
    let calc = python_calc();
    let chip = calc.coprocessor.as_ref().unwrap();
    assert_eq!(chip.mode(), ArmMode::Bootloader);
}

#[test]
fn both_processors_advance_together() {
    let mut calc = running_calc();
    let start = calc.schedule.now_timestamp();
    let before = calc.coprocessor.as_ref().unwrap().cycles;
    calc.run_cycles(480_000);
    let elapsed = (calc.schedule.now_timestamp() - start) / (7_680_000_000 / CLOCK_RATE);
    let chip = calc.coprocessor.as_ref().unwrap();
    assert!((chip.cycles - before).abs_diff(elapsed) < 10);
    assert!(calc.evaluate(&expression("arml[$20000100]")) > 1000);
}

#[test]
fn slicing_a_run_does_not_change_the_result() {
    let mut whole = running_calc();
    let mut sliced = running_calc();
    whole.run(RunLimit::instructions(90_000));
    for _ in 0..90 {
        sliced.run(RunLimit::instructions(1_000));
    }
    assert!(whole.save_state() == sliced.save_state());
}

#[test]
fn arm_breakpoints_honour_conditions_and_resume() {
    let mut calc = running_calc();
    let chip = calc.coprocessor.as_mut().unwrap();
    let id = chip
        .debug
        .add_breakpoint(CODE + 6, CODE + 6, AccessMask::EXECUTE);
    chip.debug.breakpoint_mut(id).unwrap().condition = Some(expression("arm_r0 == 5"));
    let stop = StopReason::Arm(ArmStop::Breakpoint {
        id,
        address: CODE + 6,
    });
    assert_eq!(calc.run_cycles(480_000), stop);
    assert_eq!(calc.evaluate(&expression("arml[$20000100]")), 4);
    assert_eq!(
        calc.step_arm(1, RunLimit::cycles(1000)),
        StopReason::Arm(ArmStop::Step)
    );
    assert_eq!(calc.evaluate(&expression("arml[$20000100]")), 5);
    assert_eq!(calc.run_cycles(4_800), StopReason::Limit);
}

#[test]
fn power_port_turns_the_chip_off_and_on() {
    let mut calc = running_calc();
    calc.write_port(0x000C, 4);
    assert_eq!(calc.coprocessor.as_ref().unwrap().mode(), ArmMode::Held);
    let cycles = calc.coprocessor.as_ref().unwrap().cycles;
    calc.run_cycles(480_000);
    assert_eq!(calc.coprocessor.as_ref().unwrap().cycles, cycles);
    calc.write_port(0x000C, 0);
    calc.run_cycles(480_000);
    assert!(calc.coprocessor.as_ref().unwrap().cycles > cycles);
}

#[test]
fn states_carry_the_coprocessor() {
    let mut calc = running_calc();
    calc.run_cycles(100_000);
    let saved = calc.save_state();
    let mut restored = Calc::load_state(&saved).unwrap();
    calc.run_cycles(100_000);
    restored.run_cycles(100_000);
    assert!(calc.save_state() == restored.save_state());
    for length in (0..saved.len()).rev().step_by(40_009).take(20) {
        assert!(Calc::load_state(&saved[..length]).is_err());
    }
}

#[test]
fn every_hit_of_one_instruction_is_considered() {
    let mut calc = running_calc();
    let chip = calc.coprocessor.as_mut().unwrap();
    for condition in ["0", "arm_r0 == 7"] {
        let id = chip.debug.add_breakpoint(COUNTER, COUNTER, WRITES);
        chip.debug.breakpoint_mut(id).unwrap().condition = Some(expression(condition));
    }
    let next = chip
        .debug
        .add_breakpoint(CODE + 8, CODE + 8, AccessMask::EXECUTE);
    chip.debug.breakpoint_mut(next).unwrap().condition = Some(expression("arm_r0 == 9"));
    assert!(matches!(
        calc.run_cycles(480_000),
        StopReason::Arm(ArmStop::Watchpoint {
            id: 2,
            value: 7,
            ..
        })
    ));
    assert_eq!(
        calc.run_cycles(480_000),
        StopReason::Arm(ArmStop::Breakpoint {
            id: next,
            address: CODE + 8
        })
    );
}

#[test]
fn late_spi_frames_each_give_the_coprocessor_its_time() {
    let mut calc = running_calc();
    calc.sync_coprocessor();
    calc.spi_to_coprocessor = true;
    let before = calc.coprocessor.as_ref().unwrap().cycles;
    calc.schedule.set(Event::Spi, 8);
    let first = calc.schedule.timestamp_of(Event::Spi);
    let expected = (first - calc.coprocessor.as_ref().unwrap().synced) / UNITS_PER_CYCLE;
    calc.schedule.cycles += 1_000;
    calc.spi_fired();
    let passed = calc.coprocessor.as_ref().unwrap().cycles - before;
    assert!((expected..expected + 8).contains(&passed), "{passed}");
}
