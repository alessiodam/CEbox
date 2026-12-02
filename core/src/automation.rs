use std::fmt;

use crate::{
    calc::Calc,
    debug::{RunLimit, StopReason},
    interrupt::INTERRUPT_ON,
    keys::find_key,
    lcd::LCD_PIXELS,
};

pub const DEFAULT_HOLD_FRAMES: u64 = 4;
pub const DEFAULT_GAP_FRAMES: u64 = 4;
const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;
const PROGRAM_TYPES: [u8; 2] = [0x05, 0x06];
const HIDDEN_NAME_LIMIT: u8 = b'A' - 1;
const IDLE_FRAMES: u64 = 2;
const BLINK_WINDOW_FRAMES: u64 = 45;
const MAX_START_FRAMES: u64 = 30;
const MAX_IDLE_WAIT_FRAMES: u64 = 600;

#[derive(Debug, PartialEq, Eq)]
pub enum AutomationError {
    UnknownKey(String),
    Stopped(StopReason),
    ProgramNotFound(String),
}

impl fmt::Display for AutomationError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            AutomationError::UnknownKey(name) => {
                write!(formatter, "{name} is not a calculator key")
            }
            AutomationError::Stopped(reason) => {
                write!(formatter, "emulation stopped early: {reason:?}")
            }
            AutomationError::ProgramNotFound(name) => write!(
                formatter,
                "there is no program named {name} on the calculator"
            ),
        }
    }
}

impl std::error::Error for AutomationError {}

pub fn fnv1a(pixels: &[u32]) -> u64 {
    let mut hash = FNV_OFFSET;
    for pixel in pixels {
        for byte in pixel.to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(FNV_PRIME);
        }
    }
    hash
}

impl Calc {
    pub fn run_frames(&mut self, frames: u64) -> Result<(), AutomationError> {
        match self.run(RunLimit::frames(frames)) {
            StopReason::Limit => Ok(()),
            other => Err(AutomationError::Stopped(other)),
        }
    }

    pub fn wait_for_idle(&mut self) -> Result<bool, AutomationError> {
        let mut idle = 0;
        for _ in 0..MAX_IDLE_WAIT_FRAMES {
            self.run_frames(1)?;
            if self.cpu.halted && self.schedule.interrupts.banks[0].enabled & INTERRUPT_ON != 0 {
                idle += 1;
                if idle >= IDLE_FRAMES {
                    return Ok(true);
                }
            } else {
                idle = 0;
            }
        }
        Ok(false)
    }

    pub fn press_key(
        &mut self,
        name: &str,
        hold_frames: u64,
        gap_frames: u64,
    ) -> Result<(), AutomationError> {
        let key = find_key(name).ok_or_else(|| AutomationError::UnknownKey(name.to_string()))?;
        self.wait_for_idle()?;
        self.key(key.row, key.column, true);
        let held = self.run_frames(hold_frames.max(1));
        self.key(key.row, key.column, false);
        held?;
        self.run_frames(gap_frames)
    }

    pub fn press_keys(&mut self, names: &[&str]) -> Result<(), AutomationError> {
        for name in names {
            if find_key(name).is_none() {
                return Err(AutomationError::UnknownKey((*name).to_string()));
            }
        }
        for name in names {
            self.press_key(name, DEFAULT_HOLD_FRAMES, DEFAULT_GAP_FRAMES)?;
        }
        Ok(())
    }

    pub fn screen(&self) -> Vec<u32> {
        let mut pixels = vec![0; LCD_PIXELS];
        self.render(&mut pixels);
        pixels
    }

    pub fn drawn_frame(&self) -> Vec<u32> {
        let mut pixels = vec![0; LCD_PIXELS];
        self.lcd.render(&self.ram, &mut pixels);
        pixels
    }

    pub fn screen_hash(&self) -> u64 {
        fnv1a(&self.screen())
    }

    pub fn wait_until_stable(
        &mut self,
        stable_frames: u64,
        max_frames: u64,
    ) -> Result<bool, AutomationError> {
        let window = stable_frames.max(BLINK_WINDOW_FRAMES) as usize;
        let mut recent: std::collections::VecDeque<u64> =
            std::collections::VecDeque::with_capacity(window);
        for _ in 0..max_frames {
            self.run_frames(1)?;
            if recent.len() == window {
                recent.pop_front();
            }
            recent.push_back(self.screen_hash());
            if recent.len() == window {
                let first = recent[0];
                let other = recent.iter().find(|hash| **hash != first).copied();
                let settled = recent
                    .iter()
                    .all(|hash| *hash == first || Some(*hash) == other);
                if settled {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn program_names(&self) -> Vec<Vec<u8>> {
        let mut names: Vec<Vec<u8>> = self
            .vat()
            .into_iter()
            .filter(|entry| PROGRAM_TYPES.contains(&entry.type_id))
            .map(|entry| entry.name)
            .filter(|name| name.first().is_some_and(|first| *first > HIDDEN_NAME_LIMIT))
            .collect();
        names.sort();
        names.dedup();
        names
    }

    pub fn launch_program(&mut self, name: &str) -> Result<(), AutomationError> {
        let wanted = name.trim().to_ascii_uppercase().into_bytes();
        let index = self
            .program_names()
            .iter()
            .position(|candidate| *candidate == wanted)
            .ok_or_else(|| AutomationError::ProgramNotFound(name.to_string()))?;
        self.press_keys(&["clear", "clear", "prgm"])?;
        for _ in 0..index {
            self.press_key("down", DEFAULT_HOLD_FRAMES, DEFAULT_GAP_FRAMES)?;
        }
        self.press_keys(&["enter", "enter"])?;
        for _ in 0..MAX_START_FRAMES {
            if self.program_running().is_some() {
                break;
            }
            self.run_frames(1)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_changes_with_pixels() {
        assert_ne!(fnv1a(&[0, 1]), fnv1a(&[1, 0]));
        assert_eq!(fnv1a(&[]), FNV_OFFSET);
    }

    #[test]
    fn unknown_keys_are_rejected_before_pressing() {
        let mut calc = Calc::new(&[0x18, 0xFE]).unwrap();
        assert_eq!(
            calc.press_keys(&["enter", "nope"]),
            Err(AutomationError::UnknownKey("nope".to_string()))
        );
        assert_eq!(calc.frames, 0);
    }
}
