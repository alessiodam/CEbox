use crate::{
    coprocessor::{
        ResetCause,
        adc::{Adc, TEMPERATURE_HOT_READING, TEMPERATURE_ROOM_READING},
        clocks::{
            CLOCK_ADC, CLOCK_RTC, CLOCK_SERCOM_0, CLOCK_TIMER_3, CLOCK_TIMER_4_5, CLOCK_WATCHDOG,
            Clocks,
        },
        clockwork::{ChipClock, ChipWatchdog},
        counters::Timer,
        dma::DmaController,
        pins,
        sercom::Sercom,
    },
    state::{Persist, Reader, StateError, Writer},
};

const BLOCK_SHIFT: u32 = 10;
const BRIDGES: usize = 3;
const BLOCKS_PER_BRIDGE: usize = 21;
const PLAIN_WORDS: usize = 128;
const SERCOMS: usize = 4;
const TIMERS: usize = 3;
const PROTECTION: usize = 0;
const POWER_MANAGER: usize = 1;
const SYSTEM_CONTROL: usize = 2;
const GENERIC_CLOCKS: usize = 3;
const WATCHDOG: usize = 4;
const REAL_TIME_CLOCK: usize = 5;
const SECOND_BRIDGE: usize = BLOCKS_PER_BRIDGE;
const DEVICE_SERVICE: usize = SECOND_BRIDGE + 8;
pub const FLASH_CONTROLLER: usize = SECOND_BRIDGE + 16;
pub const PINS: usize = SECOND_BRIDGE + 17;
const DMA: usize = SECOND_BRIDGE + 18;
const THIRD_BRIDGE: usize = BLOCKS_PER_BRIDGE * 2;
const FIRST_SERCOM: usize = THIRD_BRIDGE + 2;
const LAST_SERCOM: usize = FIRST_SERCOM + SERCOMS - 1;
const FIRST_TIMER: usize = THIRD_BRIDGE + 11;
const LAST_TIMER: usize = FIRST_TIMER + TIMERS - 1;
const ANALOG: usize = THIRD_BRIDGE + 16;

const PLAIN_BLOCKS: [usize; 18] = [
    POWER_MANAGER,
    SYSTEM_CONTROL,
    PINS,
    6,
    DEVICE_SERVICE,
    DMA,
    SECOND_BRIDGE + 20,
    THIRD_BRIDGE + 1,
    THIRD_BRIDGE + 8,
    THIRD_BRIDGE + 9,
    THIRD_BRIDGE + 10,
    THIRD_BRIDGE + 17,
    THIRD_BRIDGE + 18,
    THIRD_BRIDGE + 19,
    THIRD_BRIDGE + 20,
    THIRD_BRIDGE + 14,
    THIRD_BRIDGE + 15,
    THIRD_BRIDGE + 6,
];
const PINS_SLOT: usize = 2;
const FIRST_VERSION_WITH_DMA: u32 = 8;
const FIRST_DMA_REQUEST: usize = 1;

const DEVICE_ID: u32 = 0x1001_030A;
const DEVICE_ID_OFFSET: u32 = 0x18;
const PROTECTED_AT_RESET: [u32; BRIDGES] = [0, 1 << 1, 0];
const PM_FLAGS: u32 = 0x34;
const PM_CAUSE: u32 = 0x38;
const PM_DEFAULTS: [(u32, u32); 4] = [(0x14, 0x7F), (0x18, 0x7F), (0x1C, 0x7F), (0x20, 0x1_0000)];
const SYSTEM_DEFAULTS: [(u32, u32); 8] = [
    (0x10, 0x80),
    (0x14, 0x80),
    (0x18, 0x3F_0080),
    (0x1C, 0x1F),
    (0x20, 0x8707_0382),
    (0x24, 0x80),
    (0x3C, 0x2),
    (0x44, 0x80),
];
const SYSTEM_READY: u32 = 0x0C;
const SYSTEM_INTERNAL_8M: u32 = 0x20;
const SYSTEM_DFLL: u32 = 0x24;
const SYSTEM_DPLL: u32 = 0x44;
const SYSTEM_DPLL_STATUS: u32 = 0x50;
const OSCILLATOR_ENABLE: u32 = 1 << 1;
const DFLL_CLOSED_LOOP: u32 = 1 << 2;
const SOFTWARE_RESET: u32 = 1;

const CALIBRATION: [u32; 2] = [0x1700_0000, 0x7C00_5D5B];
const ROOM_TEMPERATURE: u32 = 25;
const HOT_TEMPERATURE: u32 = 85;
const SERIAL_NUMBER: u32 = 0x4345_626F;

#[derive(Clone, Debug)]
pub struct Peripherals {
    clocks: Clocks,
    watchdog: ChipWatchdog,
    clock: ChipClock,
    pub sercoms: [Sercom; SERCOMS],
    timers: [Timer; TIMERS],
    adc: Adc,
    pub dma: DmaController,
    protected: [u32; BRIDGES],
    plain: [[u32; PLAIN_WORDS]; PLAIN_BLOCKS.len()],
    pub unmodelled: bool,
}

pub fn block_of(address: u32) -> Option<usize> {
    let bridge = (address >> 24).checked_sub(0x40)? as usize;
    let index = ((address & 0xFF_FFFF) >> BLOCK_SHIFT) as usize;
    (bridge < BRIDGES && index < BLOCKS_PER_BRIDGE).then_some(bridge * BLOCKS_PER_BRIDGE + index)
}

pub fn constant(address: u32) -> Option<u32> {
    Some(match address {
        0x0080_6020 => CALIBRATION[0],
        0x0080_6024 => CALIBRATION[1],
        0x0080_6030 => ROOM_TEMPERATURE | HOT_TEMPERATURE << 12,
        0x0080_6034 => TEMPERATURE_ROOM_READING << 8 | TEMPERATURE_HOT_READING << 20,
        0x0080_A00C | 0x0080_A040 | 0x0080_A044 | 0x0080_A048 => SERIAL_NUMBER ^ address,
        _ => return None,
    })
}

impl Peripherals {
    pub fn new(cause: ResetCause) -> Peripherals {
        let mut peripherals = Peripherals {
            clocks: Clocks::new(),
            watchdog: ChipWatchdog::new(),
            clock: ChipClock::default(),
            sercoms: std::array::from_fn(|_| Sercom::new()),
            timers: std::array::from_fn(|_| Timer::new()),
            adc: Adc::new(),
            dma: DmaController::new(),
            protected: PROTECTED_AT_RESET,
            plain: [[0; PLAIN_WORDS]; PLAIN_BLOCKS.len()],
            unmodelled: false,
        };
        for (offset, value) in PM_DEFAULTS {
            peripherals.plain[0][offset as usize / 4] = value;
        }
        peripherals.plain[0][PM_CAUSE as usize / 4] = match cause {
            ResetCause::Power => 0x01,
            ResetCause::External => 0x10,
            ResetCause::Watchdog => 0x20,
            ResetCause::Software => 0x40,
        };
        for (offset, value) in SYSTEM_DEFAULTS {
            peripherals.plain[1][offset as usize / 4] = value;
        }
        peripherals
    }

    fn sercom_rate(&self, index: usize) -> u64 {
        self.clocks.rate(CLOCK_SERCOM_0 + index)
    }

    fn timer_rate(&self, index: usize) -> u64 {
        self.clocks.rate(if index == 0 {
            CLOCK_TIMER_3
        } else {
            CLOCK_TIMER_4_5
        })
    }

    pub fn select(&mut self, selected: bool) {
        self.sercoms[0].select(selected);
    }

    pub fn watchdog_bitten(&self) -> bool {
        self.watchdog.bitten
    }

    pub fn next_event(&self) -> u64 {
        let mut next = self
            .watchdog
            .next_event(self.clocks.rate(CLOCK_WATCHDOG))
            .min(self.clock.next_event(self.clocks.rate(CLOCK_RTC)))
            .min(self.adc.next_event())
            .min(self.dma.next_event());
        for sercom in &self.sercoms {
            next = next.min(sercom.next_event());
        }
        for (index, timer) in self.timers.iter().enumerate() {
            next = next.min(timer.next_event(self.timer_rate(index)));
        }
        next
    }

    pub fn dma_requests(&self) -> u64 {
        self.sercoms
            .iter()
            .enumerate()
            .fold(0, |requests, (index, sercom)| {
                let first = FIRST_DMA_REQUEST + index * 2;
                requests
                    | u64::from(sercom.has_data()) << first
                    | u64::from(sercom.wants_data()) << (first + 1)
            })
    }

    pub fn arrange_dma(&mut self, now: u64) {
        let requests = self.dma_requests();
        self.dma.arrange(requests, now);
    }

    pub fn service(&mut self, now: u64) -> Option<u8> {
        self.watchdog.service(now, self.clocks.rate(CLOCK_WATCHDOG));
        self.clock.service(now, self.clocks.rate(CLOCK_RTC));
        self.adc.service(now, self.clocks.rate(CLOCK_ADC));
        for index in 0..TIMERS {
            let rate = self.timer_rate(index);
            self.timers[index].service(now, rate);
        }
        let mut sent = None;
        for index in 0..SERCOMS {
            let rate = self.sercom_rate(index);
            let byte = self.sercoms[index].service(now, rate);
            if index == SERCOMS - 1 {
                sent = byte;
            }
        }
        sent
    }

    pub fn lines(&self) -> u32 {
        let mut lines = u32::from(self.watchdog.interrupt()) << 2
            | u32::from(self.clock.interrupt()) << 3
            | u32::from(self.dma.interrupt()) << 6
            | u32::from(self.adc.interrupt()) << 23;
        for (index, sercom) in self.sercoms.iter().enumerate() {
            lines |= u32::from(sercom.interrupt()) << (9 + index);
        }
        for (index, timer) in self.timers.iter().enumerate() {
            lines |= u32::from(timer.interrupt()) << (18 + index);
        }
        lines
    }

    pub fn write_protected(&self, block: usize) -> bool {
        self.protected[block / BLOCKS_PER_BRIDGE] >> (block % BLOCKS_PER_BRIDGE) & 1 != 0
    }

    pub fn pins(&self) -> &[u32] {
        &self.plain[PINS_SLOT]
    }

    pub fn store_pins(&mut self, offset: u32, value: u32, mask: u32) -> bool {
        pins::write(&mut self.plain[PINS_SLOT], offset, value, mask)
    }

    fn load_plain(&self, slot: usize, block: usize, offset: u32) -> Option<u32> {
        let words = &self.plain[slot];
        let value = words.get(offset as usize / 4).copied()?;
        Some(match (block, offset) {
            (PINS, _) => return pins::read(words, offset),
            (POWER_MANAGER, PM_FLAGS) => value | 1 << 16,
            (SYSTEM_CONTROL, SYSTEM_READY) => {
                let enabled = |offset: u32| words[offset as usize / 4] & OSCILLATOR_ENABLE != 0;
                let closed = words[SYSTEM_DFLL as usize / 4] & DFLL_CLOSED_LOOP != 0;
                u32::from(enabled(0x10))
                    | u32::from(enabled(0x14)) << 1
                    | u32::from(enabled(0x18)) << 2
                    | 1 << 3
                    | 1 << 4
                    | if closed { 3 << 6 } else { 0 }
                    | 1 << 9
                    | u32::from(enabled(SYSTEM_DPLL)) << 15
            }
            (SYSTEM_CONTROL, SYSTEM_DPLL_STATUS) => {
                if words[SYSTEM_DPLL as usize / 4] & OSCILLATOR_ENABLE != 0 {
                    7
                } else {
                    0
                }
            }
            (DEVICE_SERVICE, DEVICE_ID_OFFSET) => DEVICE_ID,
            _ => value,
        })
    }

    fn store_plain(&mut self, slot: usize, block: usize, offset: u32, value: u32, mask: u32) {
        if block == PINS {
            self.store_pins(offset, value, mask);
            return;
        }
        let Some(word) = self.plain[slot].get_mut(offset as usize / 4) else {
            return;
        };
        match (block, offset) {
            (POWER_MANAGER, PM_CAUSE) | (SYSTEM_CONTROL, SYSTEM_READY) => {}
            (POWER_MANAGER | SYSTEM_CONTROL, _) => {
                *word = *word & !mask | value & mask;
                if block == SYSTEM_CONTROL && offset == SYSTEM_INTERNAL_8M {
                    self.clocks.internal_prescaler = *word >> 8 & 3;
                }
            }
            (_, 0) if value & mask & SOFTWARE_RESET != 0 => {
                self.plain[slot] = [0; PLAIN_WORDS];
            }
            _ => *word = *word & !mask | value & mask,
        }
    }

    pub fn read(&mut self, block: usize, offset: u32, lanes: u32, now: u64) -> Option<u32> {
        match block {
            _ if block % BLOCKS_PER_BRIDGE == PROTECTION => {
                (offset < 8).then(|| self.protected[block / BLOCKS_PER_BRIDGE])
            }
            GENERIC_CLOCKS => self.clocks.read(offset),
            WATCHDOG => self.watchdog.read(offset),
            REAL_TIME_CLOCK => {
                self.clock.service(now, self.clocks.rate(CLOCK_RTC));
                self.clock.read(offset)
            }
            FIRST_SERCOM..=LAST_SERCOM => self.sercoms[block - FIRST_SERCOM].read(offset, lanes),
            FIRST_TIMER..=LAST_TIMER => {
                let index = block - FIRST_TIMER;
                let rate = self.timer_rate(index);
                self.timers[index].service(now, rate);
                self.timers[index].read(offset)
            }
            ANALOG => self.adc.read(offset, lanes),
            DMA => Some(self.dma.read(offset, self.dma_requests())),
            _ => {
                let slot = PLAIN_BLOCKS.iter().position(|plain| *plain == block)?;
                self.unmodelled = slot > PINS_SLOT && block != DEVICE_SERVICE;
                self.load_plain(slot, block, offset)
            }
        }
    }

    pub fn write(&mut self, block: usize, offset: u32, value: u32, mask: u32, now: u64) -> bool {
        match block {
            _ if block % BLOCKS_PER_BRIDGE == PROTECTION => {
                let bridge = block / BLOCKS_PER_BRIDGE;
                match offset {
                    0 => self.protected[bridge] &= !(value & mask),
                    4 => self.protected[bridge] |= value & mask,
                    _ => return false,
                }
                true
            }
            GENERIC_CLOCKS => {
                self.service_clocked(now);
                self.clocks.write(offset, value, mask)
            }
            WATCHDOG => self.watchdog.write(offset, value, mask, now),
            REAL_TIME_CLOCK => {
                self.clock.service(now, self.clocks.rate(CLOCK_RTC));
                self.clock.write(offset, value, mask, now)
            }
            FIRST_SERCOM..=LAST_SERCOM => {
                let index = block - FIRST_SERCOM;
                let rate = self.sercom_rate(index);
                self.sercoms[index].write(offset, value, mask, now, rate)
            }
            FIRST_TIMER..=LAST_TIMER => {
                let index = block - FIRST_TIMER;
                let rate = self.timer_rate(index);
                self.timers[index].service(now, rate);
                self.timers[index].write(offset, value, mask, now)
            }
            ANALOG => {
                let rate = self.clocks.rate(CLOCK_ADC);
                self.adc.write(offset, value, mask, now, rate)
            }
            DMA => {
                self.dma.write(offset, value, mask);
                true
            }
            _ => {
                let Some(slot) = PLAIN_BLOCKS.iter().position(|plain| *plain == block) else {
                    return false;
                };
                self.unmodelled = slot > PINS_SLOT;
                self.store_plain(slot, block, offset, value, mask);
                true
            }
        }
    }

    fn service_clocked(&mut self, now: u64) {
        self.clock.service(now, self.clocks.rate(CLOCK_RTC));
        for index in 0..TIMERS {
            let rate = self.timer_rate(index);
            self.timers[index].service(now, rate);
        }
    }
}

impl Persist for Peripherals {
    fn save(&self, writer: &mut Writer) {
        self.clocks.save(writer);
        self.watchdog.save(writer);
        self.clock.save(writer);
        for sercom in &self.sercoms {
            sercom.save(writer);
        }
        for timer in &self.timers {
            timer.save(writer);
        }
        self.adc.save(writer);
        writer.u32s(&self.protected);
        for words in &self.plain {
            writer.u32s(words);
        }
        self.dma.save(writer);
    }

    fn load(&mut self, reader: &mut Reader) -> Result<(), StateError> {
        self.clocks.load(reader)?;
        self.watchdog.load(reader)?;
        self.clock.load(reader)?;
        for sercom in &mut self.sercoms {
            sercom.load(reader)?;
        }
        for timer in &mut self.timers {
            timer.load(reader)?;
        }
        self.adc.load(reader)?;
        reader.u32s(&mut self.protected)?;
        for words in &mut self.plain {
            reader.u32s(words)?;
        }
        if reader.version >= FIRST_VERSION_WITH_DMA {
            self.dma.load(reader)?;
        }
        Ok(())
    }
}
