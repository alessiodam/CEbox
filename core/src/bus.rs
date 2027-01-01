use crate::{
    calc::Calc, control::ControlEffect, cpu::mask_mode, debug::Access, watchdog::WatchdogEffect,
};

pub const RAM_SIZE: usize = 0x6_5800;
pub const VRAM_OFFSET: usize = 0x4_0000;
pub const VRAM_SIZE: usize = 320 * 240 * 2;

const ADDRESS_MASK: u32 = 0xFF_FFFF;
const RAM_ADDRESS_MASK: u32 = 0x7_FFFF;
const UNMAPPED_CYCLES: u64 = 258;
const SERIAL_UNMAPPED_CYCLES: u64 = 2;
const RAM_READ_CYCLES: u64 = 4;
const RAM_WRITE_CYCLES: u64 = 2;
const UPCURR_FIRST: u16 = 0x02C;
const UPCURR_LAST: u16 = 0x02F;
const PORT_WRITE_DELAY: u64 = 4;
const PORT_READ_CYCLES: [u64; 16] = [2, 2, 2, 4, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3];
const PORT_WRITE_CYCLES: [u64; 16] = [2, 2, 2, 4, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3];
const PORT_MIRRORS: [u16; 16] = [
    0xFF, 0xFF, 0xFF, 0x1FF, 0xFFF, 0xFF, 0x1F, 0xFF, 0x7F, 0xFFF, 0x7F, 0xFFF, 0xFF, 0x7F, 0x7F,
    0xFFF,
];
const SERIAL_FLASH_MIRROR: u16 = 0xFFF;
const SERIAL_FLASH_STATUS: u8 = 1 << 4;
const PROTECTED_LED_PORT: u16 = 0xB00;
const EDITION_PORT: u16 = 0x03;
const FETCH_BUFFER_MASK: u8 = 15;
const FLASH_UNLOCK_SEQUENCE: [u8; 17] = [
    0xF3, 0x18, 0x00, 0xF3, 0xF3, 0xED, 0x7E, 0xED, 0x56, 0xED, 0x39, 0x28, 0xED, 0x38, 0x28, 0xCB,
    0x57,
];
const FLASH_UNLOCK_FETCH_BIT: u8 = 1 << 3;
const NOISE_COUNTER_START: u8 = 1;
const DEBUG_CONSOLE_START: u32 = 0xFB_0000;

#[derive(Clone, Debug)]
pub struct Noise {
    a: u8,
    b: u8,
    c: u8,
    x: u8,
}

impl Noise {
    pub fn new(seed: [u8; 3]) -> Noise {
        let mut noise = Noise {
            a: seed[0],
            b: seed[1],
            c: seed[2],
            x: NOISE_COUNTER_START,
        };
        noise.next();
        noise
    }

    pub fn reseed(&mut self, seed: [u8; 3]) {
        self.a ^= seed[0];
        self.b ^= seed[1];
        self.c ^= seed[2];
    }

    pub fn state(&self) -> [u8; 4] {
        [self.a, self.b, self.c, self.x]
    }

    pub fn restore(state: [u8; 4]) -> Noise {
        Noise {
            a: state[0],
            b: state[1],
            c: state[2],
            x: state[3],
        }
    }

    pub fn next(&mut self) -> u8 {
        self.x = self.x.wrapping_add(1);
        self.a ^= self.c ^ self.x;
        self.b = self.b.wrapping_add(self.a);
        self.c = self.c.wrapping_add(self.b >> 1) ^ self.a;
        self.c
    }
}

fn mmio_port(address: u32) -> Option<u16> {
    let select = address >> 6 & 0x4000;
    let limit = if select != 0 { 0xFB_0000 } else { 0xE4_0000 };
    (address < limit)
        .then(|| (0x1000 + select + (address >> 4 & 0xF000) + (address & 0xFFF)) as u16)
}

impl Calc {
    pub(crate) fn noise(&mut self) -> u8 {
        self.noise.next()
    }

    pub fn reseed_noise(&mut self, seed: [u8; 3]) {
        self.noise.reseed(seed);
    }

    pub(crate) fn unprivileged_code(&self) -> bool {
        let next = self.cpu.pc.wrapping_add(1);
        let pc = if self.serial_flash.is_some() {
            self.address_mode(next, self.cpu.adl)
        } else {
            mask_mode(next, self.cpu.adl)
        };
        pc > self.control.privileged
            && (pc < self.control.protected_start || pc > self.control.protected_end)
    }

    fn flash_unlock_sequence_seen(&self, current: u8) -> bool {
        if current != FLASH_UNLOCK_SEQUENCE[16] || !self.control.protected_ports_unlocked() {
            return false;
        }
        for (offset, expected) in FLASH_UNLOCK_SEQUENCE[..16].iter().enumerate() {
            let slot = self.fetch_index.wrapping_add(offset as u8 + 1) & FETCH_BUFFER_MASK;
            if self.fetch_buffer[usize::from(slot)] != *expected {
                return false;
            }
        }
        !self.unprivileged_code()
    }

    fn read_flash(&mut self, address: u32) -> u8 {
        if let Some(serial) = &mut self.serial_flash {
            self.schedule.cycles += serial.touch(address);
            return self.flash.data[serial.mapped(address)];
        }
        if address < self.flash_controller.limit {
            self.schedule.cycles += u64::from(self.flash_controller.wait_states);
            self.flash.read(address)
        } else {
            if address >= self.flash_controller.mapped_bytes {
                self.schedule.cycles += UNMAPPED_CYCLES;
            } else {
                self.schedule.crash();
            }
            self.noise()
        }
    }

    fn unmapped_cycles(&mut self) -> u64 {
        if self.serial_flash.is_some() {
            SERIAL_UNMAPPED_CYCLES
        } else {
            UNMAPPED_CYCLES
        }
    }

    fn write_flash(&mut self, address: u32, value: u8) {
        if let Some(serial) = &mut self.serial_flash {
            self.schedule.cycles += serial.touch(address);
            return;
        }
        if address >= self.flash_controller.mapped_bytes {
            self.schedule.cycles += UNMAPPED_CYCLES;
            return;
        }
        self.schedule.cycles += u64::from(self.flash_controller.wait_states);
        if self.control.flash_unlocked() {
            self.debug.monitor.flash_writes += 1;
            self.flash.write(address, value);
        }
    }

    pub(crate) fn read_memory(&mut self, address: u32, fetch: bool) -> u8 {
        let address = address & ADDRESS_MASK;
        let value = match address >> 20 {
            0x0..=0xB => {
                let value = self.read_flash(address);
                if fetch && self.flash_unlock_sequence_seen(value) {
                    self.control.flash_unlocked |= FLASH_UNLOCK_FETCH_BIT;
                    self.debug.monitor.flash_unlocks += 1;
                }
                value
            }
            0xC => {
                self.schedule.cycles += self.unmapped_cycles();
                self.noise()
            }
            0xD => {
                self.lcd
                    .process_dma(&mut self.schedule, &self.ram, RAM_READ_CYCLES);
                let offset = (address & RAM_ADDRESS_MASK) as usize;
                match self.ram.get(offset) {
                    Some(value) => *value,
                    None => self.noise(),
                }
            }
            _ => match mmio_port(address) {
                Some(port) => self.read_port(port),
                None => {
                    self.schedule.cycles += if (0xFB_0000..0xFF_0000).contains(&address) {
                        3
                    } else {
                        2
                    };
                    0
                }
            },
        };
        if fetch {
            self.fetch_index = self.fetch_index.wrapping_add(1) & FETCH_BUFFER_MASK;
            self.fetch_buffer[usize::from(self.fetch_index)] = value;
            if self.control.flash_unlocked & FLASH_UNLOCK_FETCH_BIT != 0 && self.unprivileged_code()
            {
                self.control.flash_unlocked &= !FLASH_UNLOCK_FETCH_BIT;
            }
            value
        } else {
            let value = if address >= self.control.protected_start
                && address <= self.control.protected_end
                && self.unprivileged_code()
            {
                0
            } else {
                value
            };
            if self.debug.armed(Access::Read) {
                self.debug_read(address, value);
            }
            value
        }
    }

    pub(crate) fn write_memory(&mut self, address: u32, value: u8) {
        let address = address & ADDRESS_MASK;
        if address >= DEBUG_CONSOLE_START || self.debug.armed(Access::Write) {
            self.debug_write(address, value);
        }
        if address == self.control.stack_limit {
            self.control.protection_status |= 1;
            self.schedule.trigger_nmi();
        }
        if address >= self.control.protected_start
            && address <= self.control.protected_end
            && self.unprivileged_code()
        {
            self.debug.monitor.privilege_violations += 1;
            self.control.protection_status |= 2;
            self.schedule.trigger_nmi();
            return;
        }
        match address >> 20 {
            0x0..=0x7 => {
                if self.unprivileged_code() {
                    self.debug.monitor.privilege_violations += 1;
                    self.control.protection_status |= 2;
                    self.schedule.trigger_nmi();
                } else {
                    self.write_flash(address, value);
                }
            }
            0x8..=0xB if self.serial_flash.is_some() => self.write_flash(address, value),
            0x8..=0xC => self.schedule.cycles += self.unmapped_cycles(),
            0xD => {
                self.lcd
                    .process_dma(&mut self.schedule, &self.ram, RAM_WRITE_CYCLES);
                if let Some(byte) = self.ram.get_mut((address & RAM_ADDRESS_MASK) as usize) {
                    *byte = value;
                }
            }
            _ => match mmio_port(address) {
                Some(port) => self.write_port(port, value),
                None => {
                    self.schedule.cycles += if (0xFB_0000..0xFF_0000).contains(&address) {
                        3
                    } else {
                        2
                    }
                }
            },
        }
    }

    pub(crate) fn read_port(&mut self, port: u16) -> u8 {
        let range = usize::from(port >> 12 & 0xF);
        self.schedule.cycles += PORT_READ_CYCLES[range];
        self.process_pending_events();
        let address = port & PORT_MIRRORS[range];
        let value = match range {
            0x0 if address == EDITION_PORT && self.serial_flash.is_some() => SERIAL_FLASH_STATUS,
            0x0 => self.control.read(address, self.usb.status()),
            0x1 => match &mut self.serial_flash {
                Some(serial) => serial.read(port & SERIAL_FLASH_MIRROR),
                None => self.flash_controller.read(address),
            },
            0x2 => self
                .sha256
                .read(address, self.control.protected_ports_unlocked()),
            0x3 => self.usb.read(address),
            0x4 => {
                if (UPCURR_FIRST..=UPCURR_LAST).contains(&address) {
                    self.lcd.process_dma(&mut self.schedule, &self.ram, 0);
                }
                self.lcd.read(address, &mut self.schedule)
            }
            0x5 => self.schedule.interrupts.read(address),
            0x6 => self.watchdog.read(address, &self.schedule),
            0x7 => self.timers.read(address, &self.schedule),
            0x8 => self.rtc.read(address, &self.schedule),
            0x9 => {
                if !self.control.protected_ports_unlocked() {
                    0
                } else if address == PROTECTED_LED_PORT {
                    self.protected_led
                } else {
                    self.protected_ports[usize::from(address & 0xFF)]
                }
            }
            0xA => self.keypad.read(address),
            0xB => self.backlight.read(address),
            0xC => self.cxxx_ports[usize::from(address & 0xFF)],
            0xD => {
                let value = self.spi.read(address, &mut self.schedule);
                self.forward_select();
                value
            }
            0xE => self.uart.read(address, &mut self.schedule),
            _ => 0,
        };
        if !self.debug.port_watches().is_empty() {
            self.debug_port_read(port, value);
        }
        value
    }

    pub(crate) fn write_port(&mut self, port: u16, value: u8) {
        let range = usize::from(port >> 12 & 0xF);
        self.schedule.cycles += PORT_WRITE_DELAY;
        self.process_pending_events();
        let address = port & PORT_MIRRORS[range];
        let frozen = !self.debug.port_watches().is_empty() && self.debug_port_write(port, value);
        match range {
            _ if frozen => {}
            0x0 => {
                let effect = self.control.write(address, value);
                self.apply_control_effect(effect);
                if self.coprocessor.is_some() {
                    self.route_spi();
                    self.coprocessor_lines_changed();
                }
            }
            0x1 => match &mut self.serial_flash {
                Some(serial) => {
                    if self.control.flash_unlocked()
                        && serial.write(port & SERIAL_FLASH_MIRROR, value, &mut self.flash.data)
                    {
                        self.debug.monitor.flash_writes += 1;
                    }
                }
                None => self.flash_controller.write(address, value),
            },
            0x2 => {
                let unlocked = self.control.protected_ports_unlocked();
                let flash_unlocked = self.control.flash_unlocked();
                self.sha256.write(address, value, unlocked, flash_unlocked);
            }
            0x3 => self
                .usb
                .write(address, value, &mut self.schedule, &mut self.ram),
            0x4 => self.lcd.write(
                address,
                value,
                self.control.cpu_speed,
                self.serial_flash.is_some(),
                &mut self.schedule,
                &self.ram,
            ),
            0x5 => self.schedule.interrupts.write(address, value),
            0x6 => {
                let effect = self.watchdog.write(address, value, &mut self.schedule);
                self.apply_watchdog_effect(effect);
            }
            0x7 => self.timers.write(address, value, &mut self.schedule),
            0x8 => self.rtc.write(address, value, &mut self.schedule),
            0x9 => {
                self.debug.monitor.protected_port_writes += 1;
                if self.control.protected_ports_unlocked() {
                    if address == PROTECTED_LED_PORT {
                        self.protected_led = value;
                    } else {
                        self.protected_ports[usize::from(address & 0xFF)] = value;
                        self.coprocessor_lines_changed();
                    }
                }
            }
            0xA => self.keypad.write(address, value, &mut self.schedule),
            0xB => self.backlight.write(address, value),
            0xC => self.cxxx_ports[usize::from(address & 0xFF)] = value,
            0xD => {
                self.spi.write(address, value, &mut self.schedule);
                self.forward_select();
            }
            0xE => self.uart.write(address, value, &mut self.schedule),
            _ => {}
        }
        self.schedule.cycles -= PORT_WRITE_DELAY - PORT_WRITE_CYCLES[range];
    }

    fn apply_control_effect(&mut self, effect: ControlEffect) {
        match effect {
            ControlEffect::None | ControlEffect::LcdEnable => {}
            ControlEffect::Crash => self.schedule.crash(),
            ControlEffect::CpuRate(rate) => self.schedule.set_cpu_rate(rate),
            ControlEffect::PanelReset => self.panel.hardware_reset(&mut self.schedule),
            ControlEffect::LcdDisable => {
                for index in VRAM_OFFSET..VRAM_OFFSET + VRAM_SIZE {
                    let value = self.noise();
                    self.ram[index] = value;
                }
            }
        }
    }

    pub(crate) fn apply_watchdog_effect(&mut self, effect: WatchdogEffect) {
        match effect {
            WatchdogEffect::None => {}
            WatchdogEffect::Reset => self.schedule.crash(),
            WatchdogEffect::Nmi => self.schedule.trigger_nmi(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reseeding_changes_the_noise_and_no_seed_keeps_it_reproducible() {
        let sample = |noise: &mut Noise| (0..64).map(|_| noise.next()).collect::<Vec<u8>>();
        let first = sample(&mut Noise::new([1, 2, 3]));
        assert_eq!(first, sample(&mut Noise::new([1, 2, 3])));
        let mut reseeded = Noise::new([1, 2, 3]);
        reseeded.reseed([0x5A, 0xC3, 0x99]);
        assert_ne!(first, sample(&mut reseeded));
    }

    #[test]
    fn mmio_addresses_map_to_port_ranges() {
        assert_eq!(mmio_port(0xE3_0010), Some(0x4010));
        assert_eq!(mmio_port(0xF0_0004), Some(0x5004));
        assert_eq!(mmio_port(0xF5_0000), Some(0xA000));
        assert_eq!(mmio_port(0xFB_0000), None);
        assert_eq!(mmio_port(0xE4_0000), None);
    }
}
