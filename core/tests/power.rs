use std::{env, fs};

use cebox_core::Calc;

const DEFAULT_ROM: &str = "/home/alessio/Projects/TI84PlusCE/ROM/rom_5.4.0034.rom";
const IDLE_FRAMES_UNTIL_POWER_OFF: u64 = 15_000;
const HOLD_FRAMES: u64 = 10;
const WAKE_FRAMES: u64 = 120;
const ON_ROW: usize = 2;
const ON_COLUMN: usize = 0;

#[test]
fn on_key_wakes_the_calculator_after_automatic_power_down() {
    let path = env::var("CEBOX_ROM").unwrap_or_else(|_| DEFAULT_ROM.to_string());
    let Ok(rom) = fs::read(path) else {
        return;
    };
    let mut calc = Calc::new(&rom).unwrap();
    calc.run_frames(IDLE_FRAMES_UNTIL_POWER_OFF).unwrap();
    assert!(calc.control.off, "TI-OS should power down when idle");
    assert!(calc.screen_text().lines.is_empty());
    calc.key(ON_ROW, ON_COLUMN, true);
    calc.run_frames(HOLD_FRAMES).unwrap();
    calc.key(ON_ROW, ON_COLUMN, false);
    calc.run_frames(WAKE_FRAMES).unwrap();
    assert!(!calc.control.off);
    assert!(!calc.screen_text().lines.is_empty());
}
