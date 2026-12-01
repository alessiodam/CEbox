use std::{env, fs};

use cebox_core::{Calc, LinkError, LinkStatus, tifile::Variable};

const DEFAULT_ROM: &str = "/home/alessio/Projects/TI84PlusCE/ROM/rom_5.4.0034.rom";
const BOOT_FRAMES: u64 = 300;
const LINK_FRAMES: u64 = 1200;
const TYPE_PROGRAM: u8 = 0x05;
const TYPE_APPVAR: u8 = 0x15;
const DISP_HI: [u8; 5] = [0xDE, 0x2A, 0x48, 0x49, 0x2A];
const PARTIAL_FRAMES: u64 = 20;
const LARGE_SIZE: usize = 3000;

fn booted_calc() -> Option<Calc> {
    let path = env::var("CEBOX_ROM").unwrap_or_else(|_| DEFAULT_ROM.to_string());
    let rom = fs::read(path).ok()?;
    let mut calc = Calc::new(&rom).ok()?;
    for _ in 0..BOOT_FRAMES {
        calc.run_frame();
    }
    Some(calc)
}

fn padded(name: &[u8]) -> [u8; 8] {
    let mut padded = [0; 8];
    padded[..name.len()].copy_from_slice(name);
    padded
}

fn program() -> Variable {
    Variable {
        type_id: TYPE_PROGRAM,
        name: padded(b"HELLO"),
        version: 0,
        archived: false,
        data: sized(&DISP_HI),
    }
}

fn sized(body: &[u8]) -> Vec<u8> {
    let mut data = (body.len() as u16).to_le_bytes().to_vec();
    data.extend_from_slice(body);
    data
}

#[test]
fn variables_round_trip_through_the_usb_link() {
    let Some(mut calc) = booted_calc() else {
        return;
    };
    let program = program();
    calc.send_variables_blocking(std::slice::from_ref(&program), LINK_FRAMES)
        .unwrap();
    assert_eq!(calc.link_status(), LinkStatus::Done);

    let listed = calc.list_variables(LINK_FRAMES).unwrap();
    let entry = listed
        .iter()
        .find(|info| info.type_id == TYPE_PROGRAM && info.display_name == "HELLO")
        .unwrap();
    assert_eq!(entry.name, program.name);
    assert_eq!(entry.size as usize, program.data.len());
    assert!(!entry.archived);

    let received = calc
        .receive_variable(TYPE_PROGRAM, b"HELLO", LINK_FRAMES)
        .unwrap();
    assert_eq!(received.data, program.data);
    assert_eq!(received.type_id, TYPE_PROGRAM);
    assert!(!received.archived);

    let appvar = Variable {
        type_id: TYPE_APPVAR,
        name: padded(b"APPV"),
        version: 0,
        archived: true,
        data: sized(b"ABCDEFGH"),
    };
    calc.send_variables_blocking(std::slice::from_ref(&appvar), LINK_FRAMES)
        .unwrap();
    for _ in 0..60 {
        calc.run_frame();
    }
    let listed = calc.list_variables(LINK_FRAMES).unwrap();
    let entry = listed
        .iter()
        .find(|info| info.type_id == TYPE_APPVAR && info.display_name == "APPV")
        .unwrap();
    assert!(entry.archived);
    let received = calc
        .receive_variable(TYPE_APPVAR, b"APPV", LINK_FRAMES)
        .unwrap();
    assert_eq!(received.data, appvar.data);
    assert!(received.archived);
}

#[test]
fn missing_variable_is_reported_and_the_link_keeps_working() {
    let Some(mut calc) = booted_calc() else {
        return;
    };
    assert_eq!(
        calc.receive_variable(TYPE_PROGRAM, b"NOPE", LINK_FRAMES),
        Err(LinkError::NotFound)
    );
    calc.send_variables_blocking(&[program()], LINK_FRAMES)
        .unwrap();
    assert!(
        calc.list_variables(LINK_FRAMES)
            .unwrap()
            .iter()
            .any(|info| info.display_name == "HELLO")
    );
}

#[test]
fn transfer_survives_a_state_round_trip() {
    let Some(mut calc) = booted_calc() else {
        return;
    };
    calc.send_variables(&[program()]).unwrap();
    for _ in 0..PARTIAL_FRAMES {
        calc.run_frame();
    }
    assert!(matches!(calc.link_status(), LinkStatus::Busy { .. }));
    let mut restored = Calc::load_state(&calc.save_state()).unwrap();
    for _ in 0..LINK_FRAMES {
        if calc.link_status()
            != (LinkStatus::Busy {
                progress: 0,
                total: 1,
            })
        {
            break;
        }
        calc.run_frame();
        restored.run_frame();
    }
    assert_eq!(calc.link_status(), LinkStatus::Done);
    assert_eq!(restored.link_status(), LinkStatus::Done);
    assert_eq!(calc.save_state(), restored.save_state());
}

#[test]
fn invalid_names_are_rejected_before_plugging_in() {
    let Some(mut calc) = booted_calc() else {
        return;
    };
    let mut bad = program();
    bad.name = padded(b"1BAD");
    assert_eq!(calc.send_variables(&[bad]), Err(LinkError::InvalidName));
    assert_eq!(calc.link_status(), LinkStatus::Idle);
}

#[test]
fn large_variables_are_split_into_raw_packets_both_ways() {
    let Some(mut calc) = booted_calc() else {
        return;
    };
    let body: Vec<u8> = (0..LARGE_SIZE).map(|index| (index * 7) as u8).collect();
    let appvar = Variable {
        type_id: TYPE_APPVAR,
        name: padded(b"BIG"),
        version: 0,
        archived: false,
        data: sized(&body),
    };
    calc.send_variables_blocking(std::slice::from_ref(&appvar), LINK_FRAMES)
        .unwrap();
    let received = calc
        .receive_variable(TYPE_APPVAR, b"BIG", LINK_FRAMES)
        .unwrap();
    assert_eq!(received.data, appvar.data);
}
