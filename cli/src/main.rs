use std::{env, fs, process::ExitCode, time::Instant};

use cebox::{protocol, script, testing};
use cebox_core::{Calc, LCD_HEIGHT, LCD_PIXELS, LCD_WIDTH, find_key, png};

const FRAMES_PER_SECOND: u64 = 60;
const DEFAULT_SECONDS: u64 = 10;
const USAGE: &str = "usage:\n  cebox boot --rom ROM [--seconds N] [--keys a,b,c] [--screenshot FILE] [--arm-firmware FILE]\n  cebox serve    JSON lines on stdin and stdout\n  cebox mcp      MCP server on stdin and stdout\n  cebox script FILE.lua [--rom ROM] [--artifacts DIR] [--timeout SECONDS]\n  cebox test [PATHS...] [--rom ROM] [--filter TEXT] [--jobs N] [--shard INDEX/COUNT] [--json FILE] [--junit FILE] [--artifacts DIR] [--timeout SECONDS]\n  cebox --version";
const KEY_HOLD_FRAMES: u64 = 6;

struct BootOptions {
    rom: String,
    seconds: u64,
    screenshot: Option<String>,
    keys: Vec<String>,
    arm_firmware: Option<String>,
}

fn parse_boot(arguments: &[String]) -> Result<BootOptions, String> {
    let mut rom = None;
    let mut seconds = DEFAULT_SECONDS;
    let mut screenshot = None;
    let mut keys = Vec::new();
    let mut arm_firmware = None;
    let mut iterator = arguments.iter();
    while let Some(argument) = iterator.next() {
        let (name, inline) = match argument.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (argument.as_str(), None),
        };
        let mut value = || {
            inline
                .clone()
                .or_else(|| iterator.next().cloned())
                .ok_or(format!("{name} needs a value"))
        };
        match name {
            "--rom" => rom = Some(value()?),
            "--seconds" => {
                let text = value()?;
                seconds = text
                    .parse()
                    .map_err(|_| format!("{text} is not a number of seconds"))?;
            }
            "--screenshot" => screenshot = Some(value()?),
            "--arm-firmware" => arm_firmware = Some(value()?),
            "--keys" => keys = value()?.split(',').map(str::to_string).collect(),
            _ => return Err(format!("unknown option {argument}")),
        }
    }
    let rom = rom.ok_or("--rom is required")?;
    Ok(BootOptions {
        rom,
        seconds,
        screenshot,
        keys,
        arm_firmware,
    })
}

fn boot(options: &BootOptions) -> Result<(), String> {
    let image = fs::read(&options.rom)
        .map_err(|error| format!("failed to read {}: {error}", options.rom))?;
    let mut calc =
        Calc::new(&image).map_err(|error| format!("failed to load {}: {error}", options.rom))?;
    if let Some(path) = &options.arm_firmware {
        let firmware = fs::read(path).map_err(|error| format!("failed to read {path}: {error}"))?;
        calc.load_arm_firmware(&firmware)
            .map_err(|error| format!("failed to load {path}: {error}"))?;
    }
    let started = Instant::now();
    for _ in 0..options.seconds * FRAMES_PER_SECOND {
        calc.run_frame();
    }
    for name in &options.keys {
        let key = find_key(name).ok_or(format!("{name} is not a calculator key"))?;
        calc.key(key.row, key.column, true);
        for _ in 0..KEY_HOLD_FRAMES {
            calc.run_frame();
        }
        calc.key(key.row, key.column, false);
        for _ in 0..KEY_HOLD_FRAMES {
            calc.run_frame();
        }
    }
    for _ in 0..FRAMES_PER_SECOND {
        calc.run_frame();
    }
    let elapsed = started.elapsed().as_secs_f64();
    println!(
        "ran {} emulated seconds in {elapsed:.2} s ({:.1}x), pc={:06X}, cycles={}, instructions={}, halted={}, ief1={}",
        options.seconds,
        options.seconds as f64 / elapsed.max(f64::EPSILON),
        calc.cpu.pc,
        calc.schedule.total_cycles(),
        calc.instructions,
        calc.cpu.halted,
        calc.schedule.ief1
    );
    if let Some(chip) = &calc.coprocessor {
        println!(
            "coprocessor is {}, pc={:08X}, instructions={}, firmware={}",
            chip.mode().name(),
            chip.cpu.pc,
            chip.instructions,
            chip.has_firmware()
        );
    }
    for entry in calc.vat() {
        println!(
            "vat| type {:02X} {:?} at {:06X}{} {}",
            entry.type_id,
            String::from_utf8_lossy(&entry.name),
            entry.data_address,
            if entry.archived { " archived" } else { "" },
            calc.variable_summary(&entry)
        );
    }
    if let Some(path) = &options.screenshot {
        let mut pixels = vec![0u32; LCD_PIXELS];
        calc.render(&mut pixels);
        fs::write(path, png::encode(&pixels, LCD_WIDTH, LCD_HEIGHT))
            .map_err(|error| format!("failed to write {path}: {error}"))?;
        println!("saved {path}");
    }
    Ok(())
}

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    if arguments.first().map(String::as_str) == Some("test") {
        return ExitCode::from(testing::run(&arguments[1..]));
    }
    let result = match arguments.first().map(String::as_str) {
        Some("boot") => parse_boot(&arguments[1..]).and_then(|options| boot(&options)),
        Some("serve") => protocol::serve()
            .map_err(|error| format!("failed to talk on stdin and stdout: {error}")),
        Some("mcp") => {
            protocol::mcp().map_err(|error| format!("failed to talk on stdin and stdout: {error}"))
        }
        Some("script") => script::run(&arguments[1..]),
        Some("--version" | "version") => {
            println!("cebox {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(1)
        }
    }
}
