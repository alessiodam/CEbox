use crate::coprocessor::{Coprocessor, ResetCause};

pub const MAX_SERIAL_BYTES: usize = 256;

const BOOTLOADER_FRAME_BITS: u8 = 8;
const SERIAL_PORT: usize = 3;
const CONTROL_PORT: usize = 0;

impl Coprocessor {
    pub(crate) fn held(&self) -> bool {
        self.held
    }

    pub(crate) fn lines_differ(&self, power_off: bool, reset_line: bool) -> bool {
        (power_off || reset_line) != self.held || power_off && !self.lost_power
    }

    pub(crate) fn set_lines(&mut self, power_off: bool, reset_line: bool) {
        let held = power_off || reset_line;
        self.lost_power |= power_off;
        if self.held && !held {
            let cause = if std::mem::take(&mut self.lost_power) {
                ResetCause::Power
            } else {
                ResetCause::External
            };
            self.reset(cause);
        }
        self.held = held;
    }

    pub fn selected(&self) -> bool {
        self.selected
    }

    pub(super) fn send_serial(&mut self, byte: u8) {
        if self.serial_out.len() < MAX_SERIAL_BYTES {
            self.serial_out.push_back(byte);
        }
    }

    pub fn select(&mut self, selected: bool) {
        if self.selected == selected {
            return;
        }
        self.selected = selected;
        if self.held {
            return;
        }
        self.monitor.spi_frames += u64::from(selected);
        if let Some(bootloader) = &mut self.bootloader {
            if !selected && bootloader.end_frame(&mut self.flash) {
                self.monitor.flash_erases += 1;
                self.monitor.flash_writes += 1;
            }
            self.reboot_when_updated();
            return;
        }
        self.peripherals.select(selected);
        self.refresh();
    }

    pub(crate) fn next_frame(&mut self) -> (u8, u32) {
        if self.held {
            return (BOOTLOADER_FRAME_BITS, 0);
        }
        if let Some(bootloader) = &self.bootloader {
            return (BOOTLOADER_FRAME_BITS, u32::from(bootloader.next_byte()));
        }
        let frame = self.peripherals.sercoms[CONTROL_PORT].next_frame();
        self.refresh();
        frame
    }

    pub fn transfer(&mut self, frame: u32) {
        if self.held {
            return;
        }
        if let Some(bootloader) = &mut self.bootloader {
            bootloader.transfer(frame as u8);
            return;
        }
        self.peripherals.sercoms[CONTROL_PORT].transfer(frame);
        self.refresh();
    }

    pub(crate) fn serial_receive(&mut self, byte: u8) {
        if self.held {
            return;
        }
        if let Some(bootloader) = &self.bootloader {
            for reply in bootloader.serial_reply(byte) {
                self.send_serial(*reply);
            }
            return;
        }
        self.peripherals.sercoms[SERIAL_PORT].receive(byte);
        self.refresh();
    }

    pub(crate) fn serial_take(&mut self) -> Option<u8> {
        self.serial_out.pop_front()
    }
}
