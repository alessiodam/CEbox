use std::{
    collections::VecDeque,
    env, fs,
    io::{BufReader, Read},
    process::{Command, ExitCode, Stdio},
};

use cebox_core::Calc;

const RECORD_WORDS: usize = 16;
const CEMU_EVENTS: [&str; 16] = [
    "Second",
    "Frame",
    "Watchdog",
    "TimerDelay",
    "Timer1",
    "Timer2",
    "Timer3",
    "OsTimer",
    "Keypad",
    "Lcd",
    "Rtc",
    "Usb",
    "UsbDevice",
    "Spi",
    "Uart",
    "Panel",
];
const RECORD_BYTES: usize = RECORD_WORDS * 4;
const HISTORY: usize = 40;
const ON_ROW: usize = 2;
const ON_COLUMN: usize = 0;
const PROGRESS_INTERVAL: u64 = 10_000_000;
const FUZZ_ADDRESS: u32 = 0xD1_0000;
const FUZZ_BYTES: u32 = 512;
const OPCODE_HALT: u8 = 0x76;
const OPCODE_NOP: u8 = 0x00;

struct Fuzz {
    state: u32,
    start: u64,
    interval: u64,
}

impl Fuzz {
    fn next(&mut self) -> u32 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 17;
        self.state ^= self.state << 5;
        self.state
    }

    fn due(&self, traced: u64) -> bool {
        self.interval != 0
            && traced >= self.start
            && (traced - self.start).is_multiple_of(self.interval)
    }

    fn apply(&mut self, calc: &mut Calc) {
        for offset in 0..FUZZ_BYTES {
            let mut value = self.next() as u8;
            if value == OPCODE_HALT {
                value = OPCODE_NOP;
            }
            calc.poke(FUZZ_ADDRESS + offset, value);
        }
        calc.jump(FUZZ_ADDRESS, true);
    }
}
const NAMES: [&str; 11] = [
    "pc", "af", "bc", "de", "hl", "ix", "iy", "sps", "spl", "i/r/mb", "mode",
];
const MASKS: [u32; 11] = [
    0xFF_FFFF,
    0xFFFF,
    0xFF_FFFF,
    0xFF_FFFF,
    0xFF_FFFF,
    0xFF_FFFF,
    0xFF_FFFF,
    0xFFFF,
    0xFF_FFFF,
    0xFFFF_FFFF,
    0x7F,
];

#[derive(Clone, Copy, PartialEq, Eq)]
struct State {
    words: [u32; 11],
    cycles: u64,
    distance: u32,
    pending: u32,
}

impl State {
    fn from_record(bytes: &[u8; RECORD_BYTES]) -> State {
        let mut raw = [0u32; RECORD_WORDS];
        for (index, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
            raw[index] = u32::from_le_bytes(*chunk);
        }
        let mut words = [0u32; 11];
        for index in 0..11 {
            words[index] = raw[index] & MASKS[index];
        }
        State {
            words,
            cycles: u64::from(raw[11]) | u64::from(raw[12]) << 32,
            distance: raw[13],
            pending: raw[14],
        }
    }

    fn from_calc(calc: &Calc) -> State {
        let cpu = &calc.cpu;
        let schedule = &calc.schedule;
        let raw = [
            cpu.pc,
            u32::from(cpu.af()),
            cpu.bc,
            cpu.de,
            cpu.hl(),
            cpu.ix(),
            cpu.iy(),
            u32::from(cpu.sps),
            cpu.spl,
            u32::from(cpu.i) | u32::from(cpu.r) << 16 | u32::from(cpu.mbase) << 24,
            u32::from(cpu.adl)
                | u32::from(cpu.madl) << 1
                | u32::from(schedule.ief1) << 2
                | u32::from(cpu.ief2) << 3
                | u32::from(cpu.im) << 4
                | u32::from(cpu.halted) << 6,
        ];
        let mut words = [0u32; 11];
        for index in 0..11 {
            words[index] = raw[index] & MASKS[index];
        }
        let banks = schedule.interrupts.banks[0];
        State {
            words,
            cycles: schedule.total_cycles(),
            distance: schedule.next.saturating_sub(schedule.cycles) as u32,
            pending: banks.status & banks.enabled,
        }
    }

    fn line(&self) -> String {
        let mut text = String::new();
        for (name, value) in NAMES.iter().zip(self.words) {
            text.push_str(&format!("{name}={value:06X} "));
        }
        text.push_str(&format!(
            "cycles={} next+{} pending={:06X}",
            self.cycles, self.distance, self.pending
        ));
        text
    }
}

fn record_event(record: &[u8; RECORD_BYTES]) -> usize {
    u32::from_le_bytes([record[60], record[61], record[62], record[63]]) as usize
}

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().collect();
    let (Some(harness), Some(rom_path), Some(count)) =
        (arguments.get(1), arguments.get(2), arguments.get(3))
    else {
        eprintln!("usage: lockstep HARNESS ROM INSTRUCTIONS [SEED START INTERVAL]");
        return ExitCode::from(1);
    };
    let fuzz_arguments: Vec<u64> = arguments
        .iter()
        .skip(4)
        .filter_map(|value| value.parse().ok())
        .collect();
    let on_key_index = |name: &str| {
        env::var(name)
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
    };
    let on_press = on_key_index("LOCKSTEP_ON_PRESS");
    let on_release = on_key_index("LOCKSTEP_ON_RELEASE");
    let mut fuzz = match fuzz_arguments.as_slice() {
        [seed, start, interval] => Some(Fuzz {
            state: *seed as u32,
            start: *start,
            interval: *interval,
        }),
        _ => None,
    };
    let rom = match fs::read(rom_path) {
        Ok(rom) => rom,
        Err(error) => {
            eprintln!("failed to read {rom_path}: {error}");
            return ExitCode::from(1);
        }
    };
    let sram_seed = "01".repeat(124);
    let mut calc = match Calc::with_revision_and_sram_seed(&rom, None, Some(&sram_seed)) {
        Ok(calc) => calc,
        Err(error) => {
            eprintln!("failed to load {rom_path}: {error}");
            return ExitCode::from(1);
        }
    };
    calc.lcd.dma = env::var_os("LOCKSTEP_NO_DMA").is_none();
    let mut child = match Command::new(harness)
        .args(
            std::iter::once(rom_path)
                .chain(std::iter::once(count))
                .chain(arguments.iter().skip(4)),
        )
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            eprintln!("failed to start {harness}: {error}");
            return ExitCode::from(1);
        }
    };
    let Some(stdout) = child.stdout.take() else {
        eprintln!("failed to read the harness output");
        return ExitCode::from(1);
    };
    let mut reader = BufReader::with_capacity(1 << 20, stdout);
    let mut history: VecDeque<State> = VecDeque::with_capacity(HISTORY);
    let mut record = [0u8; RECORD_BYTES];
    let mut index: u64 = 0;
    let mut first = true;
    let mut skip_step = false;
    loop {
        if reader.read_exact(&mut record).is_err() {
            println!("matched {index} instructions");
            let _ = child.kill();
            return ExitCode::SUCCESS;
        }
        let expected = State::from_record(&record);
        if !first && !skip_step {
            while !calc.step() {}
        }
        first = false;
        skip_step = false;
        let mut actual = State::from_calc(&calc);
        if expected.words[0] == 0 && actual.words[0] == 0 && expected.cycles == actual.cycles {
            actual.distance = expected.distance;
            actual.pending = expected.pending;
        }
        if expected != actual {
            println!("mismatch at instruction {index}");
            for state in &history {
                println!("  both     {}", state.line());
            }
            println!(
                "  cebox next {} cycles {} status {:06X} enabled {:06X}",
                calc.schedule.next,
                calc.schedule.cycles,
                calc.schedule.interrupts.banks[0].status,
                calc.schedule.interrupts.banks[0].enabled
            );
            println!(
                "  next event cemu {} cebox {:?}",
                CEMU_EVENTS.get(record_event(&record)).unwrap_or(&"?"),
                calc.schedule.next_event_id()
            );
            println!("  cemu     {}", expected.line());
            println!("  cebox    {}", actual.line());
            for (name, (left, right)) in NAMES.iter().zip(expected.words.iter().zip(actual.words)) {
                if *left != right {
                    println!("  {name}: cemu {left:06X} cebox {right:06X}");
                }
            }
            let _ = child.kill();
            return ExitCode::from(2);
        }
        if history.len() == HISTORY {
            history.pop_front();
        }
        history.push_back(actual);
        index += 1;
        if on_press == Some(index) {
            calc.key(ON_ROW, ON_COLUMN, true);
        }
        if on_release == Some(index) {
            calc.key(ON_ROW, ON_COLUMN, false);
        }
        if let Some(fuzz) = &mut fuzz
            && fuzz.due(index)
        {
            fuzz.apply(&mut calc);
            skip_step = true;
        }
        if index.is_multiple_of(PROGRESS_INTERVAL) {
            eprintln!("{index} instructions match");
        }
    }
}
