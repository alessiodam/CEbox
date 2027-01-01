use crate::{calc::Calc, debug::Access};

const REGION_SHIFT: u32 = 20;
const SERIAL_FLASH_END: u32 = 0xC0_0000;
const RAM_REGION: u32 = 0xD;
const RAM_ADDRESS_MASK: u32 = 0x7_FFFF;
const RAM_READ_CYCLES: u64 = 4;
const RAM_WRITE_CYCLES: u64 = 2;
const CURSOR_IMAGE_START: u32 = 0xE3_0800;
const CURSOR_IMAGE_END: u32 = 0xE3_0C00;
const CURSOR_IMAGE_MASK: u32 = 0x3FF;
const CURSOR_READ_CYCLES: u64 = 3;
const CURSOR_WRITE_DELAY: u64 = 4;
const CURSOR_WRITE_CYCLES: u64 = 2;
const FLASH_UNLOCK_LAST_BYTE: u8 = 0x57;
const FETCH_BUFFER_MASK: u8 = 15;
const FLASH_UNLOCK_FETCH_BIT: u8 = 1 << 3;

impl Calc {
    #[inline(always)]
    fn quick_read(&mut self, address: u32, fetch: bool) -> Option<u8> {
        if fetch {
            self.quick_flash(address, fetch)
                .or_else(|| self.quick_cursor(address))
                .or_else(|| self.quick_ram(address))
        } else {
            self.quick_ram(address)
                .or_else(|| self.quick_cursor(address))
                .or_else(|| self.quick_flash(address, fetch))
        }
    }

    #[inline(always)]
    fn quick_ram(&mut self, address: u32) -> Option<u8> {
        if address >> REGION_SHIFT != RAM_REGION {
            return None;
        }
        let value = *self.ram.get((address & RAM_ADDRESS_MASK) as usize)?;
        if !self.schedule.memory_access_quiet() {
            return None;
        }
        self.schedule.quiet_memory_access(RAM_READ_CYCLES);
        Some(value)
    }

    #[inline(always)]
    fn quick_flash(&mut self, address: u32, fetch: bool) -> Option<u8> {
        if address >= self.flash_controller.limit {
            return self.quick_serial(address, fetch);
        }
        let value = self.flash.idle_read(address)?;
        if fetch && value == FLASH_UNLOCK_LAST_BYTE {
            return None;
        }
        self.schedule.cycles += u64::from(self.flash_controller.wait_states);
        Some(value)
    }

    #[inline(always)]
    fn quick_serial(&mut self, address: u32, fetch: bool) -> Option<u8> {
        if address >= SERIAL_FLASH_END {
            return None;
        }
        let serial = self.serial_flash.as_mut()?;
        let value = *self.flash.data.get(serial.mapped(address))?;
        if fetch && value == FLASH_UNLOCK_LAST_BYTE {
            return None;
        }
        self.schedule.cycles += serial.touch(address);
        Some(value)
    }

    #[inline(always)]
    fn quick_cursor(&mut self, address: u32) -> Option<u8> {
        if !(CURSOR_IMAGE_START..CURSOR_IMAGE_END).contains(&address)
            || self.schedule.event_due_after(CURSOR_READ_CYCLES)
            || !self.debug.port_watches().is_empty()
        {
            return None;
        }
        self.schedule.cycles += CURSOR_READ_CYCLES;
        Some(self.lcd.cursor_image[(address & CURSOR_IMAGE_MASK) as usize])
    }

    #[inline(always)]
    pub(crate) fn fetch_into_prefetch(&mut self, address: u32) {
        match self.quick_read(address, true) {
            Some(value) => {
                self.fetch_index = self.fetch_index.wrapping_add(1) & FETCH_BUFFER_MASK;
                self.fetch_buffer[usize::from(self.fetch_index)] = value;
                if self.control.flash_unlocked & FLASH_UNLOCK_FETCH_BIT != 0 {
                    self.relock_flash_and_prefetch(value);
                } else {
                    self.cpu.prefetch = value;
                }
            }
            None => self.slow_prefetch(address),
        }
    }

    #[inline(never)]
    fn slow_prefetch(&mut self, address: u32) {
        self.cpu.prefetch = self.read_memory(address, true);
    }

    #[inline(never)]
    fn relock_flash_and_prefetch(&mut self, value: u8) {
        if self.unprivileged_code() {
            self.control.flash_unlocked &= !FLASH_UNLOCK_FETCH_BIT;
        }
        self.cpu.prefetch = value;
    }

    #[inline(always)]
    pub(crate) fn read_data(&mut self, address: u32) -> u8 {
        if !self.debug.armed(Access::Read)
            && !self.control.protects(address)
            && let Some(value) = self.quick_read(address, false)
        {
            return value;
        }
        self.slow_read(address)
    }

    #[inline(never)]
    fn slow_read(&mut self, address: u32) -> u8 {
        self.read_memory(address, false)
    }

    #[inline(always)]
    pub(crate) fn write_data(&mut self, address: u32, value: u8) {
        if !self.debug.armed(Access::Write)
            && address != self.control.stack_limit
            && !self.control.protects(address)
        {
            if address >> REGION_SHIFT == RAM_REGION
                && self.schedule.memory_access_quiet()
                && let Some(byte) = self.ram.get_mut((address & RAM_ADDRESS_MASK) as usize)
            {
                *byte = value;
                self.schedule.quiet_memory_access(RAM_WRITE_CYCLES);
                return;
            }
            if (CURSOR_IMAGE_START..CURSOR_IMAGE_END).contains(&address)
                && self.lcd.cursor_control == 0
                && !self.schedule.event_due_after(CURSOR_WRITE_DELAY)
                && self.debug.port_watches().is_empty()
            {
                self.lcd.cursor_image[(address & CURSOR_IMAGE_MASK) as usize] = value;
                self.schedule.cycles += CURSOR_WRITE_CYCLES;
                return;
            }
        }
        self.slow_write(address, value);
    }

    #[inline(never)]
    fn slow_write(&mut self, address: u32, value: u8) {
        self.write_memory(address, value);
    }
}
