use std::{env, fs};

use cebox_core::{Calc, ScreenText, basic::tokenize, tifile::Variable};

const DEFAULT_ROM: &str = "/home/alessio/Projects/TI84PlusCE/ROM/rom_5.4.0034.rom";
const BOOT_FRAMES: u64 = 300;
const LINK_FRAMES: u64 = 1200;
const SETTLE_FRAMES: u64 = 12;
const MAX_SETTLE_FRAMES: u64 = 600;
const TYPE_PROGRAM: u8 = 0x05;
const NAME_SIZE: usize = 8;
const BLINK_FRAMES: u64 = 60;

fn booted_calc() -> Option<Calc> {
    let path = env::var("CEBOX_ROM").unwrap_or_else(|_| DEFAULT_ROM.to_string());
    let rom = fs::read(path).ok()?;
    let mut calc = Calc::new(&rom).ok()?;
    calc.run_frames(BOOT_FRAMES).ok()?;
    Some(calc)
}

fn press(calc: &mut Calc, keys: &[&str]) -> ScreenText {
    calc.press_keys(keys).unwrap();
    calc.wait_until_stable(SETTLE_FRAMES, MAX_SETTLE_FRAMES)
        .unwrap();
    calc.screen_text()
}

fn send_program(calc: &mut Calc, name: &[u8], source: &str) {
    let body = tokenize(source).unwrap();
    let mut data = (body.len() as u16).to_le_bytes().to_vec();
    data.extend_from_slice(&body);
    let mut padded = [0; NAME_SIZE];
    padded[..name.len()].copy_from_slice(name);
    let program = Variable {
        type_id: TYPE_PROGRAM,
        name: padded,
        version: 0,
        archived: false,
        data,
    };
    calc.send_variables_blocking(&[program], LINK_FRAMES)
        .unwrap();
}

fn line_texts(text: &ScreenText) -> Vec<&str> {
    text.lines.iter().map(|line| line.text.as_str()).collect()
}

#[test]
fn boot_screen_and_home_screen_arithmetic_read_as_text() {
    let Some(mut calc) = booted_calc() else {
        return;
    };
    let boot = calc.screen_text();
    assert_eq!(
        line_texts(&boot),
        [
            "NORMAL FLOAT AUTO REAL RADIAN MP",
            "TI-84 Plus CE",
            "5.4.0.0034",
            "RAM Cleared"
        ]
    );
    assert!(!boot.lines[0].large);
    assert!(boot.lines[1].large);

    let home = press(&mut calc, &["clear", "2", "add", "2", "enter"]);
    assert_eq!(
        line_texts(&home),
        ["NORMAL FLOAT AUTO REAL RADIAN MP", "2+2", "4"]
    );
    assert!(home.lines[2].x > home.lines[1].x);
    assert!(home.lines[2].y > home.lines[1].y);
}

#[test]
fn mode_menu_options_read_with_highlighted_choices() {
    let Some(mut calc) = booted_calc() else {
        return;
    };
    let mode = press(&mut calc, &["mode"]);
    let lines = line_texts(&mode);
    assert_eq!(lines[1], "MATHPRINT  CLASSIC");
    assert!(lines[2].ends_with("SCI  ENG"));
    assert_eq!(lines[3], "FLOAT  0 1 2 3 4 5 6 7 8 9");
    assert_eq!(lines[4], "RADIAN  DEGREE");
    assert!(mode.contains("STAT DIAGNOSTICS: OFF  ON"));
    let mut seen = false;
    for _ in 0..BLINK_FRAMES {
        calc.run_frames(1).unwrap();
        seen |= calc.screen_text().contains("NORMAL  SCI  ENG");
    }
    assert!(seen, "the blinking selection never showed NORMAL");
}

#[test]
fn math_menu_reads_the_inverted_selected_entry() {
    let Some(mut calc) = booted_calc() else {
        return;
    };
    let math = press(&mut calc, &["math"]);
    let lines = line_texts(&math);
    assert_eq!(lines[1], "MATH NUM CMPLX PROB FRAC");
    assert_eq!(lines[2], "1:\u{25b6}Frac");
    assert_eq!(lines[3], "2:\u{25b6}Dec");
    assert!(math.contains("8:nDeriv("));
}

#[test]
fn program_output_on_home_and_graph_screens_reads_as_text() {
    let Some(mut calc) = booted_calc() else {
        return;
    };
    send_program(
        &mut calc,
        b"SHOW",
        "ClrDraw\nTextColor(RED)\nText(10,10,\"GRAPH TXT 12\")\nPause \nClrHome\nDisp \"HELLO WORLD\",42\nOutput(5,3,\"abc xyz\")\nPause \n",
    );
    calc.launch_program("SHOW").unwrap();
    calc.wait_until_stable(SETTLE_FRAMES, MAX_SETTLE_FRAMES)
        .unwrap();
    let graph = calc.screen_text();
    assert!(
        graph
            .lines
            .iter()
            .any(|line| line.text == "GRAPH TXT 12" && !line.large)
    );

    let home = press(&mut calc, &["enter"]);
    let lines = line_texts(&home);
    assert!(lines.contains(&"HELLO WORLD"));
    assert!(lines.contains(&"42"));
    let output = home
        .lines
        .iter()
        .find(|line| line.text == "abc xyz")
        .unwrap();
    assert!(output.large);
    assert_eq!(output.x, 26);

    let done = press(&mut calc, &["enter"]);
    assert!(done.contains("Done"));
}
