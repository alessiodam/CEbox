use std::{env, fs, iter};

use cebox_core::{
    Calc, LinkError, LinkStatus,
    flashfile::{self, FlashFile, FlashKind},
    tifile::TYPE_APPLICATION,
};

const DEFAULT_ROM: &str = "/home/alessio/Projects/TI84PlusCE/ROM/rom_5.4.0034.rom";
const TOOLCHAIN_APP: &str =
    "/home/alessio/Projects/TI84PlusCE/toolchain_libify/demoapp/bin/DemoApp.8ek";
const BOOT_FRAMES: u64 = 300;
const LINK_FRAMES: u64 = 1200;
const OS_FRAMES: u64 = 6000;
const PARTIAL_FRAMES: u64 = 200;
const INVALID_CERTIFICATE: u16 = 0x002C;
const OS_START: usize = 0x2_0000;
const FIELD_HEADER: usize = 2;
const LONG_LENGTH: usize = 4;
const SHORT_LENGTH: usize = 2;
const PADDING_PATCH: usize = 0x2_0080;
const PADDING_GARBAGE: u8 = 0x55;
const APP_NAME: &[u8] = b"TinyApp";
const APP_BODY_AT: usize = 0xFC;
const APP_BODY_PADDING: usize = 0x40;
const SIGNATURE_SIZE: usize = 0x100;

fn rom() -> Option<Vec<u8>> {
    fs::read(env::var("CEBOX_ROM").unwrap_or_else(|_| DEFAULT_ROM.to_string())).ok()
}

fn booted(rom: &[u8]) -> Calc {
    let mut calc = Calc::new(rom).unwrap();
    for _ in 0..BOOT_FRAMES {
        calc.run_frame();
    }
    calc
}

fn unsigned_application() -> FlashFile {
    let mut fields = vec![0x81, 0x12, 0x13, 0x0F, 0x81, 0x2D, 0x0B];
    fields.extend_from_slice(b"5.0.0.0089\0");
    fields.extend_from_slice(&[0x81, 0x32, 0x59, 0x00, 0x81, 0x40 | APP_NAME.len() as u8]);
    fields.extend_from_slice(APP_NAME);
    fields.extend_from_slice(&[0x81, 0xA1, 0x07]);
    fields.extend_from_slice(&[0x03, 0x26, 0x09, 0x04, 0x21, 0xBB, 0x6E, 0xDC]);
    let padding = APP_BODY_AT - FIELD_HEADER - LONG_LENGTH - fields.len() - 3;
    fields.extend_from_slice(&[0x00, 0x0D, padding as u8]);
    fields.extend(iter::repeat_n(0, padding));
    let mut body = b"eZ8".to_vec();
    body.extend_from_slice(APP_NAME);
    body.extend(iter::repeat_n(0, APP_BODY_PADDING));
    fields.extend_from_slice(&[0x81, 0x7F]);
    fields.extend_from_slice(&(body.len() as u32).to_be_bytes());
    fields.extend_from_slice(&body);
    let mut data = vec![0x81, 0x0F];
    data.extend_from_slice(&(fields.len() as u32).to_be_bytes());
    data.extend_from_slice(&fields);
    data.extend_from_slice(&[0x02, 0x3E, 0x01, 0x00]);
    data.extend(iter::repeat_n(0xFF, SIGNATURE_SIZE));
    FlashFile {
        kind: FlashKind::Application,
        name: APP_NAME.to_vec(),
        revision: (5, 0),
        data,
    }
}

fn installed_os(rom: &[u8]) -> FlashFile {
    let length_at = OS_START + FIELD_HEADER;
    let length = u32::from_be_bytes(rom[length_at..length_at + LONG_LENGTH].try_into().unwrap());
    let signature = length_at + LONG_LENGTH + length as usize;
    let size_at = signature + FIELD_HEADER;
    let size = u16::from_be_bytes(rom[size_at..size_at + SHORT_LENGTH].try_into().unwrap());
    let end = size_at + SHORT_LENGTH + usize::from(size);
    let file = flashfile::write(&FlashFile {
        kind: FlashKind::OperatingSystem,
        name: b"basecode".to_vec(),
        revision: (5, 4),
        data: rom[OS_START..end].to_vec(),
    });
    flashfile::parse(&file).unwrap()
}

fn applications(calc: &mut Calc) -> Vec<String> {
    calc.list_variables(LINK_FRAMES)
        .unwrap()
        .into_iter()
        .filter(|info| info.type_id == TYPE_APPLICATION)
        .map(|info| info.display_name)
        .collect()
}

#[test]
fn unsigned_applications_are_refused_with_an_invalid_certificate() {
    let Some(rom) = rom() else {
        return;
    };
    let mut candidates = vec![unsigned_application()];
    if let Ok(file) = fs::read(TOOLCHAIN_APP) {
        candidates.push(flashfile::parse(&file).unwrap());
    }
    let mut calc = booted(&rom);
    for application in candidates {
        assert_eq!(
            calc.send_flash_file_blocking(&application, LINK_FRAMES),
            Err(LinkError::Calculator(INVALID_CERTIFICATE))
        );
        assert!(applications(&mut calc).is_empty());
    }
}

#[test]
fn signed_application_installs_and_is_listed() {
    let (Some(rom), Ok(path)) = (rom(), env::var("CEBOX_APP")) else {
        return;
    };
    let application = flashfile::parse(&fs::read(path).unwrap()).unwrap();
    let mut calc = booted(&rom);
    calc.send_flash_file_blocking(&application, LINK_FRAMES)
        .unwrap();
    let name = String::from_utf8_lossy(&application.name).into_owned();
    assert!(applications(&mut calc).contains(&name));
}

#[test]
fn operating_system_resend_rewrites_flash_and_reboots() {
    let Some(rom) = rom() else {
        return;
    };
    let os = installed_os(&rom);
    let mut calc = booted(&rom);
    calc.flash.data[PADDING_PATCH] = PADDING_GARBAGE;
    calc.send_flash_file(&os).unwrap();
    for _ in 0..PARTIAL_FRAMES {
        calc.run_frame();
    }
    assert!(matches!(calc.link_status(), LinkStatus::Busy { .. }));
    let mut calc = Calc::load_state(&calc.save_state()).unwrap();
    for _ in 0..OS_FRAMES {
        if calc.link_status() == LinkStatus::Done {
            break;
        }
        calc.run_frame();
    }
    assert_eq!(calc.link_status(), LinkStatus::Done);
    let resets = calc.resets;
    for _ in 0..BOOT_FRAMES * 4 {
        calc.run_frame();
    }
    assert!(calc.resets > resets);
    assert_eq!(
        &calc.flash.data[OS_START..OS_START + os.data.len()],
        &os.data[..]
    );
    assert!(calc.list_variables(LINK_FRAMES).is_ok());
}
