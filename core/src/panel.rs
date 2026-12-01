use crate::{
    panel_memory::{FrameMemory, ROWS as MEMORY_ROWS},
    schedule::{Clock, Event, Schedule},
    state::{Persist, Reader, StateError, Writer},
};

pub const PANEL_CLOCK_RATE: u64 = 9_800_000;

const PARAMETER_BIT: u32 = 1 << 8;
const MODE_SLEEP: u8 = 1 << 0;
const MODE_OFF: u8 = 1 << 1;
const MODE_PARTIAL: u8 = 1 << 3;
const MODE_IDLE: u8 = 1 << 4;
const MODE_SCROLL: u8 = 1 << 5;
const DISPLAY_MCU: u8 = 0;
const DISPLAY_RESERVED: u8 = 3;
const COLUMNS: u64 = 240;
const ROWS: u64 = 320;
const HORIZONTAL_BACK_PORCH: u64 = 10;
const FRONT_PORCH_UNIT: u64 = 16;
const PARTIAL_PORCH_UNIT: u64 = 4;
const RAMCTRL_RESET: [u8; 2] = [0x00, 0x30];
const PORCTRL_RESET: [u8; 5] = [12, 12, 0, 0x33, 0x33];
const FRCTRL1_RESET: [u8; 3] = [0x00, 0x0F, 0x0F];
const FRCTRL2_RESET: u8 = 0x0F;
const COLMOD_RESET: u8 = 0x66;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Register {
    #[default]
    None,
    Madctl,
    Colmod,
    Ramctrl,
    Porctrl,
    Frctrl1,
    Frctrl2,
    Columns,
    Rows,
    MemoryWrite,
    ScrollDefinition,
    ScrollStart,
    PartialArea,
    PartialControl,
    DigitalGammaEnable,
    DigitalGammaRed,
    DigitalGammaBlue,
}

const REGISTERS: [Register; 17] = [
    Register::None,
    Register::Madctl,
    Register::Colmod,
    Register::Ramctrl,
    Register::Porctrl,
    Register::Frctrl1,
    Register::Frctrl2,
    Register::Columns,
    Register::Rows,
    Register::MemoryWrite,
    Register::ScrollDefinition,
    Register::ScrollStart,
    Register::PartialArea,
    Register::PartialControl,
    Register::DigitalGammaEnable,
    Register::DigitalGammaRed,
    Register::DigitalGammaBlue,
];
const GAMMA_ENTRIES: usize = 64;
const GAMMA_STEP: u8 = 4;
const LAST_ROW_ADDRESS: u16 = MEMORY_ROWS as u16 - 1;
const ROW_ADDRESS_MASK: u16 = 0x1FF;
const NON_DISPLAY_LEVEL: u8 = 1 << 7;
const DIGITAL_GAMMA_ENABLE: u8 = 1 << 2;

fn identity_gamma() -> [u8; GAMMA_ENTRIES] {
    std::array::from_fn(|index| index as u8 * GAMMA_STEP)
}

#[derive(Clone, Debug)]
pub struct Panel {
    pub madctl: u8,
    pub colmod: u8,
    pub inverted: bool,
    ramctrl: [u8; 2],
    porctrl: [u8; 5],
    frctrl1: [u8; 3],
    frctrl2: u8,
    pub mode: u8,
    pub pending_mode: u8,
    display_mode: u8,
    command: u8,
    target: Register,
    parameter: usize,
    pub memory: FrameMemory,
    pub capture_pending: bool,
    pub partial: [u16; 2],
    pub non_display_level: bool,
    pub digital_gamma: bool,
    pub gamma_red: [u8; GAMMA_ENTRIES],
    pub gamma_blue: [u8; GAMMA_ENTRIES],
}

impl Default for Panel {
    fn default() -> Panel {
        Panel {
            madctl: 0,
            colmod: COLMOD_RESET,
            inverted: false,
            ramctrl: RAMCTRL_RESET,
            porctrl: PORCTRL_RESET,
            frctrl1: FRCTRL1_RESET,
            frctrl2: FRCTRL2_RESET,
            mode: MODE_SLEEP | MODE_OFF,
            pending_mode: MODE_SLEEP | MODE_OFF,
            display_mode: DISPLAY_MCU,
            command: 0,
            target: Register::None,
            parameter: 0,
            memory: FrameMemory::default(),
            capture_pending: false,
            partial: [0, LAST_ROW_ADDRESS],
            non_display_level: false,
            digital_gamma: false,
            gamma_red: identity_gamma(),
            gamma_blue: identity_gamma(),
        }
    }
}

fn set_half(word: &mut u16, index: usize, value: u8) {
    *word = if index.is_multiple_of(2) {
        (*word & 0x00FF) | u16::from(value) << 8
    } else {
        (*word & 0xFF00) | u16::from(value)
    };
}

impl Panel {
    fn requested_display_mode(&self) -> u8 {
        self.ramctrl[0] & 3
    }

    pub fn shows_memory(&self) -> bool {
        self.next_is_mcu()
    }

    pub fn scrolling(&self) -> bool {
        self.pending_mode & MODE_SCROLL != 0
    }

    pub fn partial_mode(&self) -> bool {
        self.pending_mode & MODE_PARTIAL != 0
    }

    pub fn idle_mode(&self) -> bool {
        self.pending_mode & MODE_IDLE != 0
    }

    fn next_is_mcu(&self) -> bool {
        matches!(
            self.requested_display_mode(),
            DISPLAY_MCU | DISPLAY_RESERVED
        )
    }

    fn clock_rate(&self) -> u64 {
        PANEL_CLOCK_RATE >> (self.frctrl1[0] & 3)
    }

    fn start_frame(&mut self, schedule: &mut Schedule) -> u64 {
        if schedule.active(Event::Panel) {
            schedule.clear(Event::Panel);
        }
        self.mode = self.pending_mode;
        let requested = self.requested_display_mode();
        self.display_mode = if requested == DISPLAY_RESERVED {
            DISPLAY_MCU
        } else {
            requested
        };
        let reduced = self.mode & (MODE_IDLE | MODE_PARTIAL) != 0;
        let partial = self.mode & MODE_PARTIAL != 0;
        let (mut back, mut front) = if self.porctrl[2] & 1 != 0 && reduced {
            let packed = if partial {
                self.porctrl[4]
            } else {
                self.porctrl[3]
            };
            (
                u64::from(packed >> 4) * PARTIAL_PORCH_UNIT,
                u64::from(packed & 0xF) * PARTIAL_PORCH_UNIT,
            )
        } else {
            (
                u64::from(self.porctrl[0] & 0x7F),
                u64::from(self.porctrl[1] & 0x7F),
            )
        };
        if front < 1 || self.display_mode == 2 {
            front = 1;
        }
        back = back.max(1);
        let return_period = if self.frctrl1[0] & 0x10 != 0 && reduced {
            if partial {
                self.frctrl1[2]
            } else {
                self.frctrl1[1]
            }
        } else {
            self.frctrl2
        };
        let horizontal_front = u64::from(return_period & 0x1F) * FRONT_PORCH_UNIT;
        let ticks_per_line = COLUMNS + horizontal_front;
        (HORIZONTAL_BACK_PORCH + ticks_per_line) * (back + ROWS + front)
    }

    pub fn hardware_reset(&mut self, schedule: &mut Schedule) {
        *self = Panel::default();
        let ticks = self.start_frame(schedule);
        schedule.set_clock_rate(Clock::Panel, self.clock_rate());
        schedule.set(Event::Panel, ticks);
    }

    fn software_reset(&mut self, schedule: &mut Schedule) {
        let madctl = self.madctl;
        let colmod = self.colmod;
        self.hardware_reset(schedule);
        self.madctl = madctl;
        self.colmod = colmod;
    }

    pub fn fired(&mut self, schedule: &mut Schedule) {
        if self.next_is_mcu() {
            let ticks = self.start_frame(schedule);
            schedule.repeat(Event::Panel, ticks);
        }
    }

    pub fn transfer(&mut self, frame: u32, schedule: &mut Schedule) {
        let value = frame as u8;
        if frame & PARAMETER_BIT != 0 {
            self.parameter_byte(value, schedule);
        } else {
            self.command_byte(value, schedule);
        }
    }

    fn command_byte(&mut self, command: u8, schedule: &mut Schedule) {
        self.command = command;
        self.parameter = 0;
        self.target = Register::None;
        match command {
            0x01 => self.software_reset(schedule),
            0x10 => self.pending_mode |= MODE_SLEEP,
            0x11 => self.pending_mode &= !MODE_SLEEP,
            0x12 => self.pending_mode |= MODE_PARTIAL,
            0x13 => self.pending_mode &= !(MODE_PARTIAL | MODE_SCROLL),
            0x20 => self.inverted = false,
            0x21 => self.inverted = true,
            0x28 => self.pending_mode |= MODE_OFF,
            0x29 => self.pending_mode &= !MODE_OFF,
            0x2A => self.target = Register::Columns,
            0x2B => self.target = Register::Rows,
            0x2C => {
                self.target = Register::MemoryWrite;
                self.memory.begin_write(true);
            }
            0x3C => {
                self.target = Register::MemoryWrite;
                self.memory.begin_write(false);
            }
            0x33 => self.target = Register::ScrollDefinition,
            0x30 => self.target = Register::PartialArea,
            0xB5 => self.target = Register::PartialControl,
            0xBA => self.target = Register::DigitalGammaEnable,
            0xE2 => self.target = Register::DigitalGammaRed,
            0xE3 => self.target = Register::DigitalGammaBlue,
            0x36 => self.target = Register::Madctl,
            0x37 => {
                self.pending_mode |= MODE_SCROLL;
                self.target = Register::ScrollStart;
            }
            0x38 => self.pending_mode &= !MODE_IDLE,
            0x39 => self.pending_mode |= MODE_IDLE,
            0x3A => self.target = Register::Colmod,
            0xB0 => self.target = Register::Ramctrl,
            0xB2 => self.target = Register::Porctrl,
            0xB3 => self.target = Register::Frctrl1,
            0xC6 => self.target = Register::Frctrl2,
            _ => {}
        }
    }

    fn parameter_byte(&mut self, value: u8, schedule: &mut Schedule) {
        let index = self.parameter;
        self.parameter = self.parameter.saturating_add(1).min(u8::MAX as usize);
        match (self.target, index) {
            (Register::Madctl, 0) => self.madctl = value,
            (Register::Colmod, 0) => self.colmod = value,
            (Register::Ramctrl, 0) => {
                let was_memory = self.next_is_mcu();
                self.ramctrl[0] = value;
                if !was_memory && self.next_is_mcu() {
                    self.capture_pending = true;
                }
                if self.next_is_mcu() && self.display_mode == 1 {
                    let ticks = self.start_frame(schedule);
                    schedule.set(Event::Panel, ticks);
                }
            }
            (Register::Ramctrl, 1) => self.ramctrl[1] = value,
            (Register::Porctrl, index) if index < self.porctrl.len() => self.porctrl[index] = value,
            (Register::Frctrl1, index) if index < self.frctrl1.len() => {
                let old = self.frctrl1[index];
                self.frctrl1[index] = value;
                if index == 0 && (old ^ value) & 3 != 0 {
                    schedule.set_clock_rate(Clock::Panel, self.clock_rate());
                }
            }
            (Register::Frctrl2, 0) => self.frctrl2 = value,
            (Register::Columns, index) if index < 4 => {
                set_half(&mut self.memory.columns[index / 2], index, value)
            }
            (Register::Rows, index) if index < 4 => {
                set_half(&mut self.memory.rows[index / 2], index, value)
            }
            (Register::MemoryWrite, _) => {
                let (colmod, madctl) = (self.colmod, self.madctl);
                self.memory.write_byte(value, colmod, madctl);
            }
            (Register::ScrollDefinition, index) if index < 6 => {
                set_half(&mut self.memory.scroll[index / 2], index, value)
            }
            (Register::ScrollStart, index) if index < 2 => {
                set_half(&mut self.memory.scroll[3], index, value)
            }
            (Register::PartialArea, index) if index < 4 => {
                set_half(&mut self.partial[index / 2], index, value);
                self.partial[index / 2] &= ROW_ADDRESS_MASK;
            }
            (Register::PartialControl, 0) => {
                self.non_display_level = value & NON_DISPLAY_LEVEL != 0
            }
            (Register::DigitalGammaEnable, 0) => {
                self.digital_gamma = value & DIGITAL_GAMMA_ENABLE != 0
            }
            (Register::DigitalGammaRed, index) if index < GAMMA_ENTRIES => {
                self.gamma_red[index] = value
            }
            (Register::DigitalGammaBlue, index) if index < GAMMA_ENTRIES => {
                self.gamma_blue[index] = value
            }
            _ => {}
        }
    }
}

impl Persist for Panel {
    fn save(&self, writer: &mut Writer) {
        for value in [
            self.madctl,
            self.colmod,
            self.ramctrl[0],
            self.ramctrl[1],
            self.frctrl2,
            self.mode,
            self.pending_mode,
            self.display_mode,
            self.command,
        ] {
            writer.u8(value);
        }
        writer.bool(self.inverted);
        writer.bytes(&self.porctrl);
        writer.bytes(&self.frctrl1);
        writer.u8(REGISTERS
            .iter()
            .position(|register| *register == self.target)
            .unwrap_or(0) as u8);
        writer.usize(self.parameter.min(u8::MAX as usize));
        writer.bool(self.capture_pending);
        self.memory.save(writer);
        writer.u32(u32::from(self.partial[0]));
        writer.u32(u32::from(self.partial[1]));
        writer.bool(self.non_display_level);
        writer.bool(self.digital_gamma);
        writer.bytes(&self.gamma_red);
        writer.bytes(&self.gamma_blue);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.madctl = reader.u8()?;
        self.colmod = reader.u8()?;
        self.ramctrl = [reader.u8()?, reader.u8()?];
        self.frctrl2 = reader.u8()?;
        self.mode = reader.u8()?;
        self.pending_mode = reader.u8()?;
        self.display_mode = reader.choice(4, "panel display mode")?;
        self.command = reader.u8()?;
        self.inverted = reader.bool()?;
        reader.bytes_into(&mut self.porctrl, "panel porch")?;
        reader.bytes_into(&mut self.frctrl1, "panel frame rate")?;
        self.target =
            REGISTERS[usize::from(reader.choice(REGISTERS.len() as u8, "panel register")?)];
        self.parameter = reader.usize(u8::MAX as usize, "panel parameter")?;
        self.capture_pending = reader.bool()?;
        self.memory.load(reader)?;
        self.partial = [
            reader.u32()? as u16 & ROW_ADDRESS_MASK,
            reader.u32()? as u16 & ROW_ADDRESS_MASK,
        ];
        self.non_display_level = reader.bool()?;
        self.digital_gamma = reader.bool()?;
        reader.bytes_into(&mut self.gamma_red, "panel red gamma")?;
        reader.bytes_into(&mut self.gamma_blue, "panel blue gamma")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_frame_matches_default_timing() {
        let mut panel = Panel::default();
        let mut schedule = Schedule::new();
        schedule.reset();
        assert_eq!(panel.start_frame(&mut schedule), 490 * 344);
    }

    #[test]
    fn rgb_mode_stops_the_frame_event() {
        let mut panel = Panel::default();
        let mut schedule = Schedule::new();
        schedule.reset();
        panel.hardware_reset(&mut schedule);
        assert!(schedule.active(Event::Panel));
        panel.transfer(0xB0, &mut schedule);
        panel.transfer(PARAMETER_BIT | 0x11, &mut schedule);
        schedule.clear(Event::Panel);
        panel.fired(&mut schedule);
        assert!(!schedule.active(Event::Panel));
    }
}
