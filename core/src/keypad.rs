use crate::{
    interrupt::{INTERRUPT_KEYPAD, INTERRUPT_ON, INTERRUPT_WAKE},
    schedule::{Event, Schedule},
    state::{Persist, Reader, StateError, Writer},
};

pub const KEY_ROWS: usize = 8;
pub const KEY_COLUMNS: usize = 8;

const DATA_ROWS: usize = 16;
const COLUMN_MASK: u16 = (1 << KEY_COLUMNS) - 1;
const ON_ROW: usize = 2;
const ON_COLUMN: usize = 0;
const ON_PRESSED: u8 = 1;
const ON_EDGE: u8 = 2;
const STATUS_SCAN_DONE: u8 = 1;
const STATUS_DATA_CHANGED: u8 = 2;
const STATUS_ANY_KEY: u8 = 4;
const SCAN_SETUP_TICKS: u64 = 2;

#[derive(Clone, Debug)]
pub struct Keypad {
    pub control: u32,
    pub size: u32,
    pub row: u8,
    pub status: u8,
    pub enable: u8,
    pub data: [u16; DATA_ROWS],
    pub gpio_enable: u32,
    key_map: [u16; KEY_ROWS],
    on_key: u8,
    pub ghosting: bool,
}

fn byte_of(value: u32, shift: u32) -> u8 {
    (value >> shift) as u8
}

fn with_byte(value: u32, shift: u32, byte: u8) -> u32 {
    (value & !(0xFF << shift)) | (u32::from(byte) << shift)
}

impl Keypad {
    pub fn new() -> Keypad {
        Keypad {
            control: 0,
            size: 0,
            row: 0,
            status: 0,
            enable: 0,
            data: [0; DATA_ROWS],
            gpio_enable: 0,
            key_map: [0; KEY_ROWS],
            on_key: 0,
            ghosting: true,
        }
    }

    pub fn reset(&mut self) {
        self.row = 0;
        self.size = (self.size & 0xFFFF) | 0xFFFF_0000;
    }

    fn mode(&self) -> u32 {
        self.control & 3
    }

    fn row_wait(&self) -> u64 {
        u64::from(self.control >> 2 & 0x3FFF)
    }

    fn scan_wait(&self) -> u64 {
        u64::from(self.control >> 16)
    }

    fn rows(&self) -> u8 {
        self.size as u8
    }

    fn columns(&self) -> u8 {
        (self.size >> 8) as u8
    }

    fn mask(&self) -> u16 {
        (self.size >> 16) as u16
    }

    fn row_limit(&self) -> usize {
        usize::from(self.rows()).min(DATA_ROWS)
    }

    fn actual_row_limit(&self) -> usize {
        usize::from(self.rows()).min(KEY_ROWS)
    }

    fn data_mask(&self) -> u16 {
        let columns = usize::from(self.columns()).min(KEY_COLUMNS);
        (1 << columns) - 1
    }

    fn query_row(&mut self, row: usize) -> u16 {
        let data = self.key_map[row];
        self.key_map[row] &= COLUMN_MASK;
        (data | data >> KEY_COLUMNS) & COLUMN_MASK
    }

    fn update_interrupt(&self, schedule: &mut Schedule) {
        schedule.set_interrupt(INTERRUPT_KEYPAD, self.status & self.enable != 0);
    }

    pub fn key_event(&mut self, row: usize, column: usize, pressed: bool) -> bool {
        if row == ON_ROW && column == ON_COLUMN {
            if pressed {
                self.on_key |= ON_EDGE | ON_PRESSED;
            } else {
                self.on_key &= !ON_PRESSED;
            }
            return true;
        }
        if row >= KEY_ROWS || column >= KEY_COLUMNS {
            return false;
        }
        if pressed {
            self.key_map[row] |= (1 | 1 << KEY_COLUMNS) << column;
        } else {
            self.key_map[row] &= !(1 << column);
        }
        true
    }

    pub fn pressed(&self, row: usize, column: usize) -> bool {
        if row == ON_ROW && column == ON_COLUMN {
            return self.on_key & ON_PRESSED != 0;
        }
        self.key_map
            .get(row)
            .is_some_and(|keys| keys & 1 << column != 0)
    }

    fn held(&self, row: usize) -> u16 {
        self.key_map[row] & COLUMN_MASK
    }

    fn ghosted(&self, data: u16, queried: u16) -> u16 {
        if !self.ghosting || data == 0 || data & self.data_mask() == self.data_mask() {
            return data;
        }
        let mut columns = data;
        loop {
            let reached = (0..KEY_ROWS)
                .filter(|row| queried & 1 << row == 0)
                .map(|row| self.held(row))
                .filter(|held| held.count_ones() >= 2 && held & columns != 0)
                .fold(columns, |reached, held| reached | held);
            if reached == columns {
                return columns;
            }
            columns = reached;
        }
    }

    pub fn any_key_check(&mut self, schedule: &mut Schedule) {
        if self.mode() != 1 {
            return;
        }
        let mask = self.mask();
        let mut any = 0;
        for row in 0..self.actual_row_limit() {
            if mask & 1 << row != 0 {
                any |= self.query_row(row);
            }
        }
        let all_rows = (1u16 << KEY_ROWS) - 1;
        let queried = mask & ((1 << self.actual_row_limit()) - 1);
        if queried != all_rows {
            any = self.ghosted(any, queried);
        }
        any &= self.data_mask();
        for row in 0..self.row_limit() {
            if mask & 1 << row != 0 {
                self.data[row] = any;
            }
        }
        if any & mask != 0 {
            self.status |= STATUS_ANY_KEY;
            self.update_interrupt(schedule);
        }
    }

    pub fn on_key_check(&mut self, schedule: &mut Schedule, off: &mut bool) -> bool {
        let state = self.on_key;
        self.on_key &= ON_PRESSED;
        schedule.set_interrupt(INTERRUPT_ON, state != 0);
        if state == ON_EDGE {
            schedule.set_interrupt(INTERRUPT_ON, false);
        }
        if state & ON_EDGE != 0 && *off {
            *off = false;
            schedule.pulse_interrupt(INTERRUPT_WAKE);
            return true;
        }
        false
    }

    pub fn scan_fired(&mut self, schedule: &mut Schedule) {
        let row = usize::from(self.row);
        self.row = self.row.wrapping_add(1);
        if row < self.row_limit() {
            let data = if row < KEY_ROWS {
                let queried = self.query_row(row);
                self.ghosted(queried, 1 << row) & self.data_mask()
            } else {
                0
            };
            if self.data[row] != data {
                self.status |= STATUS_DATA_CHANGED;
                self.data[row] = data;
            }
        }
        if self.row < self.rows() {
            schedule.repeat(Event::Keypad, self.row_wait());
        } else {
            self.status |= STATUS_SCAN_DONE;
            if self.mode() & 1 != 0 {
                self.row = 0;
                schedule.repeat(
                    Event::Keypad,
                    SCAN_SETUP_TICKS + self.scan_wait() + self.row_wait(),
                );
            } else {
                self.control &= !3;
            }
        }
        self.update_interrupt(schedule);
    }

    pub fn read(&self, port: u16) -> u8 {
        let index = port >> 2 & 0x7F;
        let shift = u32::from(port & 3) << 3;
        match index {
            0x00 => byte_of(self.control, shift),
            0x01 => byte_of(self.size, shift),
            0x02 => byte_of(u32::from(self.status & self.enable), shift),
            0x03 => byte_of(u32::from(self.enable), shift),
            0x04..=0x0B => {
                let row = usize::from((port - 0x10) >> 1 & 15);
                byte_of(u32::from(self.data[row]), u32::from(port & 1) << 3)
            }
            0x10 => byte_of(self.gpio_enable, shift),
            _ => 0,
        }
    }

    pub fn write(&mut self, port: u16, value: u8, schedule: &mut Schedule) {
        let index = port >> 2 & 0x7F;
        let shift = u32::from(port & 3) << 3;
        match index {
            0x00 => {
                self.control = with_byte(self.control, shift, value);
                if self.mode() & 2 != 0 {
                    self.row = 0;
                    schedule.set(Event::Keypad, self.row_wait());
                } else {
                    schedule.clear(Event::Keypad);
                    self.any_key_check(schedule);
                }
            }
            0x01 => {
                self.size = with_byte(self.size, shift, value);
                self.any_key_check(schedule);
            }
            0x02 => {
                let current = byte_of(u32::from(self.status), shift);
                let status = with_byte(u32::from(self.status), shift, current & !value);
                self.status = status as u8;
                self.any_key_check(schedule);
                self.update_interrupt(schedule);
            }
            0x03 => {
                let enable = with_byte(u32::from(self.enable), shift, value & 7);
                self.enable = enable as u8;
                self.update_interrupt(schedule);
            }
            0x10 => self.gpio_enable = with_byte(self.gpio_enable, shift, value),
            _ => {}
        }
    }
}

impl Default for Keypad {
    fn default() -> Keypad {
        Keypad::new()
    }
}

impl Persist for Keypad {
    fn save(&self, writer: &mut Writer) {
        writer.u32(self.control);
        writer.u32(self.size);
        writer.u8(self.row);
        writer.u8(self.status);
        writer.u8(self.enable);
        writer.u16s(&self.data);
        writer.u32(self.gpio_enable);
        writer.u16s(&self.key_map);
        writer.u8(self.on_key);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.control = reader.u32()?;
        self.size = reader.u32()?;
        self.row = reader.u8()?;
        self.status = reader.u8()?;
        self.enable = reader.u8()?;
        reader.u16s(&mut self.data)?;
        self.gpio_enable = reader.u32()?;
        reader.u16s(&mut self.key_map)?;
        self.on_key = reader.u8()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_scan_reports_pressed_key() {
        let mut schedule = Schedule::new();
        schedule.reset();
        let mut keypad = Keypad::new();
        keypad.reset();
        keypad.key_event(6, 0, true);
        keypad.write(0x04, 8, &mut schedule);
        keypad.write(0x05, 8, &mut schedule);
        keypad.write(0x00, 2, &mut schedule);
        for _ in 0..8 {
            keypad.scan_fired(&mut schedule);
        }
        assert_eq!(keypad.read(0x1C), 1);
        assert_eq!(keypad.status & STATUS_SCAN_DONE, STATUS_SCAN_DONE);
    }

    fn scanned(ghosting: bool, keys: &[(usize, usize)]) -> [u16; KEY_ROWS] {
        let mut schedule = Schedule::new();
        schedule.reset();
        let mut keypad = Keypad::new();
        keypad.reset();
        keypad.ghosting = ghosting;
        for (row, column) in keys {
            keypad.key_event(*row, *column, true);
        }
        keypad.write(0x04, 8, &mut schedule);
        keypad.write(0x05, 8, &mut schedule);
        keypad.write(0x00, 2, &mut schedule);
        for _ in 0..KEY_ROWS {
            keypad.scan_fired(&mut schedule);
        }
        let mut rows = [0; KEY_ROWS];
        rows.copy_from_slice(&keypad.data[..KEY_ROWS]);
        rows
    }

    #[test]
    fn three_keys_in_a_rectangle_ghost_the_fourth_corner() {
        let keys = [(1, 0), (1, 1), (3, 1)];
        let ghosted = scanned(true, &keys);
        assert_eq!(ghosted[1], 0b11);
        assert_eq!(ghosted[3], 0b11);
        let clean = scanned(false, &keys);
        assert_eq!(clean[3], 0b10);
    }

    #[test]
    fn ghosting_follows_chains_but_needs_two_keys_per_row() {
        let chained = scanned(true, &[(1, 0), (1, 1), (3, 1), (3, 2), (5, 2)]);
        assert_eq!(chained[5], 0b111);
        let single = scanned(true, &[(1, 0), (4, 0), (4, 3)]);
        assert_eq!(single[1], 0b1001);
        let apart = scanned(true, &[(1, 0), (4, 1), (4, 2)]);
        assert_eq!(apart[1], 0b1);
    }
}
