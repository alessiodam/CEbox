use std::{env, fs};

use cebox_core::{
    Calc,
    basic::tokenize,
    debug::{RunLimit, StopReason},
    tifile::Variable,
};

const DEFAULT_ROM: &str = "/home/alessio/Projects/TI84PlusCE/ROM/rom_5.4.0034.rom";
const BOOT_FRAMES: u64 = 300;
const LINK_FRAMES: u64 = 2400;
const STEP_CYCLES: u64 = 48_000_000 * 5;
const SOURCE: &str = "For(I,1,30)\nEnd\n1\u{2192}A\n2\u{2192}B\n3\u{2192}C\nPause \n4\u{2192}D";
const MAX_LOOP_STEPS: usize = 200;

fn booted_calc() -> Option<Calc> {
    let path = env::var("CEBOX_ROM").unwrap_or_else(|_| DEFAULT_ROM.to_string());
    let rom = fs::read(path).ok()?;
    let mut calc = Calc::new(&rom).ok()?;
    calc.run_frames(BOOT_FRAMES).ok()?;
    Some(calc)
}

fn send_step_program(calc: &mut Calc) {
    let tokens = tokenize(SOURCE).unwrap();
    let mut data = (tokens.len() as u16).to_le_bytes().to_vec();
    data.extend_from_slice(&tokens);
    let mut name = [0u8; 8];
    name[..4].copy_from_slice(b"STEP");
    let program = Variable {
        type_id: 0x05,
        name,
        version: 0,
        archived: false,
        data,
    };
    calc.send_variables_blocking(&[program], LINK_FRAMES)
        .unwrap();
}

#[test]
fn stepping_basic_moves_one_line_at_a_time() {
    let Some(mut calc) = booted_calc() else {
        return;
    };
    send_step_program(&mut calc);
    calc.launch_program("STEP").unwrap();
    let mut steps = 0;
    while calc
        .basic_position()
        .is_some_and(|position| position.line < 2)
    {
        assert_eq!(
            calc.step_basic_line(RunLimit::cycles(STEP_CYCLES)),
            StopReason::Step
        );
        steps += 1;
        assert!(steps < MAX_LOOP_STEPS, "the loop never ended");
    }
    let mut lines = Vec::new();
    for _ in 0..3 {
        lines.push(calc.basic_position().expect("the program is running").line);
        assert_eq!(
            calc.step_basic_line(RunLimit::cycles(STEP_CYCLES)),
            StopReason::Step
        );
    }
    let position = calc.basic_position().expect("the program waits at Pause");
    assert_eq!(position.name, "STEP");
    assert_eq!(lines, vec![2, 3, 4]);
    assert_eq!(position.line, 5);
}

#[test]
fn source_breakpoints_stop_on_their_line_of_their_program_only() {
    let Some(mut calc) = booted_calc() else {
        return;
    };
    send_step_program(&mut calc);
    calc.debug.set_basic_breakpoint("OTHER", 2, true);
    calc.debug.set_basic_breakpoint("STEP", 3, true);
    calc.launch_program("STEP").unwrap();
    assert_eq!(
        calc.run(RunLimit::cycles(STEP_CYCLES)),
        StopReason::BasicBreakpoint { line: 3 }
    );
    let position = calc.basic_position().expect("the program is running");
    assert_eq!((position.name.as_str(), position.line), ("STEP", 3));
    assert_eq!(calc.run(RunLimit::cycles(STEP_CYCLES)), StopReason::Limit);
    assert_eq!(calc.basic_position().map(|position| position.line), Some(5));
    calc.debug.clear_basic_breakpoints();
    assert!(calc.debug.basic_breakpoints().is_empty());
}
