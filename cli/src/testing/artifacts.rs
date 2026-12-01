use std::{
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

use cebox_core::{
    Calc, LCD_HEIGHT, LCD_WIDTH,
    debug::HISTORY_SIZE,
    disassembler::{Symbols, disassemble},
    png,
};

use crate::commands::screen::history_lines;

const MAX_NAME_LENGTH: usize = 80;
const ADDRESS_MASK: u32 = 0xFF_FFFF;
const STACK_WORDS: u32 = 8;
const WORD_BYTES: u32 = 3;
const MAX_TRACE_LOG_ENTRIES: usize = 200;

pub fn safe_name(text: &str) -> String {
    let mut name: String = text
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '.') {
                character
            } else {
                '_'
            }
        })
        .take(MAX_NAME_LENGTH)
        .collect();
    while name.starts_with('.') {
        name.replace_range(..1, "_");
    }
    if name.is_empty() {
        "_".to_string()
    } else {
        name
    }
}

pub fn test_folder(root: &Path, file: &str, test: &str) -> PathBuf {
    root.join(safe_name(file)).join(safe_name(test))
}

pub fn trace(calc: &Calc, message: &str, output: &str) -> String {
    let cpu = &calc.cpu;
    let mut text = String::new();
    let _ = writeln!(text, "failure: {message}\n");
    let _ = writeln!(
        text,
        "registers:\n  af={:04X} bc={:06X} de={:06X} hl={:06X} ix={:06X} iy={:06X}\n  spl={:06X} sps={:04X} pc={:06X} i={:04X} r={:02X} mbase={:02X} adl={} madl={} halted={} ief1={}",
        cpu.af(),
        cpu.bc,
        cpu.de,
        cpu.hl(),
        cpu.ix(),
        cpu.iy(),
        cpu.spl,
        cpu.sps,
        cpu.pc,
        cpu.i,
        cpu.r,
        cpu.mbase,
        cpu.adl,
        cpu.madl,
        cpu.halted,
        calc.schedule.ief1
    );
    let _ = writeln!(
        text,
        "  frames={} cycles={} instructions={}\n",
        calc.frames,
        calc.schedule.total_cycles(),
        calc.instructions
    );
    let _ = writeln!(text, "call stack (innermost first):");
    for frame in calc.debug.frames.iter().rev() {
        let _ = writeln!(
            text,
            "  {:?} to {:06X}, returns to {:06X}, stack {:06X}",
            frame.kind, frame.target, frame.return_address, frame.stack
        );
    }
    let _ = writeln!(text, "\nstack words at spl:");
    for index in 0..STACK_WORDS {
        let address = cpu.spl.wrapping_add(index * WORD_BYTES) & ADDRESS_MASK;
        let _ = writeln!(text, "  {address:06X}: {:06X}", calc.peek_long(address));
    }
    let _ = writeln!(
        text,
        "\nlast executed instructions (address, cycles), oldest first:"
    );
    for line in history_lines(calc, HISTORY_SIZE) {
        let _ = writeln!(text, "  {line}");
    }
    let _ = writeln!(text, "\nnext instruction:");
    let mut read = |at: u32| calc.peek(at);
    let next = disassemble(&mut read, cpu.pc, cpu.adl, &Symbols::new());
    let _ = writeln!(text, "  {:06X}  {}", cpu.pc, next.text);
    let console = &calc.debug.console;
    let _ = writeln!(
        text,
        "\nconsole output:\n{}",
        String::from_utf8_lossy(&console.output)
    );
    let _ = writeln!(
        text,
        "console errors:\n{}",
        String::from_utf8_lossy(&console.errors)
    );
    let _ = writeln!(text, "logpoints, oldest first:");
    let log = calc.debug.log();
    let skipped = log.len().saturating_sub(MAX_TRACE_LOG_ENTRIES);
    if skipped > 0 || calc.debug.dropped_log_entries() > 0 {
        let _ = writeln!(
            text,
            "  ({} earlier entries left out)",
            skipped as u64 + calc.debug.dropped_log_entries()
        );
    }
    for entry in log.iter().skip(skipped) {
        let _ = writeln!(
            text,
            "  #{} at {:06X} cycle {}: {}",
            entry.breakpoint, entry.pc, entry.cycles, entry.text
        );
    }
    let _ = writeln!(text, "\nlua output:\n{output}");
    text
}

pub fn save(
    folder: &Path,
    calc: &Calc,
    message: &str,
    output: &str,
) -> Result<Vec<String>, String> {
    fs::create_dir_all(folder)
        .map_err(|error| format!("failed to create {}: {error}", folder.display()))?;
    let files = [
        (
            "screenshot.png",
            png::encode(&calc.screen(), LCD_WIDTH, LCD_HEIGHT),
        ),
        ("state.cebox", calc.save_state()),
        ("trace.txt", trace(calc, message, output).into_bytes()),
    ];
    let mut saved = Vec::new();
    for (name, bytes) in files {
        let path = folder.join(name);
        fs::write(&path, bytes)
            .map_err(|error| format!("failed to write {}: {error}", path.display()))?;
        saved.push(path.to_string_lossy().into_owned());
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_for_file_systems() {
        assert_eq!(safe_name("home > adds 2+2"), "home___adds_2_2");
        assert_eq!(safe_name("../../etc"), "_._.._etc");
        assert_eq!(safe_name(""), "_");
        assert_eq!(safe_name(&"x".repeat(300)).len(), MAX_NAME_LENGTH);
    }
}
