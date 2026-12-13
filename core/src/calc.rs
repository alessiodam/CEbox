use crate::{
    backlight::Backlight,
    bus::{Noise, RAM_SIZE, SRAM_SEED_BYTES, SramSeed},
    control::Control,
    cpu::Cpu,
    debug::{Debugger, RunLimit, StopReason},
    flash::{FLASH_SIZE, FlashChip, FlashController},
    keypad::Keypad,
    lcd::{LCD_PIXELS, Lcd},
    panel::Panel,
    rom::{self, Revision, RomError},
    rtc::Rtc,
    schedule::{Event, SIGNAL_ANY_KEY, SIGNAL_ON_KEY, SIGNAL_RESET, Schedule},
    sha256::Sha256,
    spi::Spi,
    state::{Persist, Reader, StateError, Writer},
    timers::Timers,
    uart::Uart,
    usb::Usb,
    watchdog::Watchdog,
};

const PORT_PAGE: usize = 0x100;
const FETCH_BUFFER_SIZE: usize = 16;
const BATTERY_STATUS_AFTER_WAKE: u8 = !1;

fn parse_sram_seed(text: &str) -> Option<SramSeed> {
    let text = text.trim();
    if text.len() != SRAM_SEED_BYTES * 2 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut seed = [0; SRAM_SEED_BYTES];
    for (index, byte) in seed.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(seed)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Phase {
    Events,
    Top,
    Inner,
}

#[derive(Clone, Debug)]
pub struct Calc {
    pub cpu: Cpu,
    pub schedule: Schedule,
    pub flash: FlashChip,
    pub ram: Vec<u8>,
    pub flash_controller: FlashController,
    pub control: Control,
    pub timers: Timers,
    pub rtc: Rtc,
    pub keypad: Keypad,
    pub lcd: Lcd,
    pub sha256: Sha256,
    pub watchdog: Watchdog,
    pub backlight: Backlight,
    pub spi: Spi,
    pub panel: Panel,
    pub uart: Uart,
    pub usb: Usb,
    pub protected_ports: [u8; PORT_PAGE],
    pub protected_led: u8,
    pub cxxx_ports: [u8; PORT_PAGE],
    pub revision: Revision,
    pub resets: u64,
    pub frames: u64,
    pub instructions: u64,
    pub debug: Debugger,
    pub(crate) cycles_before_resets: u64,
    pub(crate) noise: Noise,
    pub(crate) fetch_buffer: [u8; FETCH_BUFFER_SIZE],
    pub(crate) fetch_index: u8,
    pub(crate) phase: Phase,
}

impl Calc {
    pub fn new(rom_image: &[u8]) -> Result<Calc, RomError> {
        Calc::with_revision(rom_image, None)
    }

    pub fn with_revision(rom_image: &[u8], chosen: Option<Revision>) -> Result<Calc, RomError> {
        Calc::with_revision_and_sram_seed(rom_image, chosen, None)
    }

    pub fn with_revision_and_sram_seed(
        rom_image: &[u8],
        chosen: Option<Revision>,
        seed: Option<&str>,
    ) -> Result<Calc, RomError> {
        let (flash, detected) = rom::prepare(rom_image)?;
        let revision = chosen.unwrap_or(detected);
        let environment_seed = if seed.is_none() {
            match std::env::var("CEBOX_SRAM_SEED") {
                Ok(seed) => Some(seed),
                Err(std::env::VarError::NotPresent) => None,
                Err(std::env::VarError::NotUnicode(_)) => return Err(RomError::InvalidSramSeed),
            }
        } else {
            None
        };
        let seed = match seed.or(environment_seed.as_deref()) {
            Some(seed) => parse_sram_seed(seed).ok_or(RomError::InvalidSramSeed)?,
            None => {
                let mut seed = [0; SRAM_SEED_BYTES];
                getrandom::fill(&mut seed).map_err(RomError::Randomness)?;
                seed
            }
        };
        let mut calc = Calc::with_flash(flash, revision, Noise::new(seed));
        calc.schedule.reset();
        calc.reset_devices();
        Ok(calc)
    }

    fn with_flash(flash: Vec<u8>, revision: Revision, noise: Noise) -> Calc {
        Calc {
            cpu: Cpu::default(),
            schedule: Schedule::new(),
            flash: FlashChip::new(flash),
            ram: vec![0; RAM_SIZE],
            flash_controller: FlashController::default(),
            control: Control::new(),
            timers: Timers::default(),
            rtc: Rtc::default(),
            keypad: Keypad::new(),
            lcd: Lcd::new(),
            sha256: Sha256::default(),
            watchdog: Watchdog::default(),
            backlight: Backlight::new(),
            spi: Spi::default(),
            panel: Panel::default(),
            uart: Uart::default(),
            usb: Usb::new(),
            protected_ports: [0; PORT_PAGE],
            protected_led: 0,
            cxxx_ports: [0; PORT_PAGE],
            revision,
            resets: 0,
            frames: 0,
            instructions: 0,
            debug: Debugger::new(),
            cycles_before_resets: 0,
            noise,
            fetch_buffer: [0; FETCH_BUFFER_SIZE],
            fetch_index: 0,
            phase: Phase::Events,
        }
    }

    pub fn save_state(&self) -> Vec<u8> {
        let mut writer = Writer::new();
        writer.u8(match self.revision {
            Revision::PreA => 0,
            Revision::I => 1,
        });
        writer.u8(match self.phase {
            Phase::Events => 0,
            Phase::Top => 1,
            Phase::Inner => 2,
        });
        writer.u64(self.resets);
        writer.u64(self.frames);
        writer.u64(self.instructions);
        // Persist both the original seed and the current generator state.
        writer.bytes(&self.noise.state());
        writer.bytes(&self.fetch_buffer);
        writer.u8(self.fetch_index);
        writer.bytes(&self.protected_ports);
        writer.u8(self.protected_led);
        writer.bytes(&self.cxxx_ports);
        writer.bytes(&self.ram);
        self.cpu.save(&mut writer);
        self.schedule.save(&mut writer);
        self.flash.save(&mut writer);
        self.flash_controller.save(&mut writer);
        self.control.save(&mut writer);
        self.timers.save(&mut writer);
        self.rtc.save(&mut writer);
        self.keypad.save(&mut writer);
        self.lcd.save(&mut writer);
        self.sha256.save(&mut writer);
        self.watchdog.save(&mut writer);
        self.backlight.save(&mut writer);
        self.spi.save(&mut writer);
        self.panel.save(&mut writer);
        self.uart.save(&mut writer);
        self.usb.save(&mut writer);
        writer.finish()
    }

    pub fn load_state(bytes: &[u8]) -> Result<Calc, StateError> {
        let mut reader = Reader::new(bytes)?;
        let revision = match reader.choice(2, "revision")? {
            0 => Revision::PreA,
            _ => Revision::I,
        };
        let phase = match reader.choice(3, "phase")? {
            0 => Phase::Events,
            1 => Phase::Top,
            _ => Phase::Inner,
        };
        let resets = reader.u64()?;
        let frames = reader.u64()?;
        let instructions = reader.u64()?;
        let mut noise_state = [0u8; SRAM_SEED_BYTES + 16];
        reader.bytes_into(&mut noise_state, "noise")?;
        let mut calc = Calc::with_flash(
            vec![0xFF; FLASH_SIZE],
            revision,
            Noise::restore(noise_state),
        );
        calc.phase = phase;
        calc.resets = resets;
        calc.frames = frames;
        calc.instructions = instructions;
        reader.bytes_into(&mut calc.fetch_buffer, "fetch buffer")?;
        calc.fetch_index = reader.u8()? & (FETCH_BUFFER_SIZE as u8 - 1);
        reader.bytes_into(&mut calc.protected_ports, "protected ports")?;
        calc.protected_led = reader.u8()?;
        reader.bytes_into(&mut calc.cxxx_ports, "ports")?;
        reader.bytes_into(&mut calc.ram, "ram")?;
        calc.cpu.load(&mut reader)?;
        calc.schedule.load(&mut reader)?;
        calc.flash.load(&mut reader)?;
        calc.flash_controller.load(&mut reader)?;
        calc.control.load(&mut reader)?;
        calc.timers.load(&mut reader)?;
        calc.rtc.load(&mut reader)?;
        calc.keypad.load(&mut reader)?;
        calc.lcd.load(&mut reader)?;
        calc.sha256.load(&mut reader)?;
        calc.watchdog.load(&mut reader)?;
        calc.backlight.load(&mut reader)?;
        calc.spi.load(&mut reader)?;
        calc.panel.load(&mut reader)?;
        calc.uart.load(&mut reader)?;
        calc.usb.load(&mut reader)?;
        reader.finish()?;
        Ok(calc)
    }

    pub fn sram_seed(&self) -> SramSeed {
        self.noise.seed()
    }

    pub fn sram_seed_hex(&self) -> String {
        self.noise
            .seed()
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect()
    }

    pub(crate) fn im2_supported(&self) -> bool {
        self.revision == Revision::PreA
    }

    pub fn reset(&mut self) {
        self.cycles_before_resets = self.elapsed_cycles();
        self.resets += 1;
        self.schedule.reset_carrying_cycles();
        self.reset_devices();
    }

    pub fn elapsed_cycles(&self) -> u64 {
        self.cycles_before_resets
            .wrapping_add(self.schedule.total_cycles())
    }

    fn reset_devices(&mut self) {
        self.flash_controller.reset();
        self.ram.fill(0);
        self.flash.reset();
        self.lcd.reset();
        self.keypad.reset();
        self.timers.reset(&mut self.schedule);
        self.rtc.reset(&mut self.schedule);
        self.watchdog.reset();
        self.cpu.reset();
        self.schedule.nmi = false;
        self.schedule.ief1 = false;
        self.schedule.ei_pending = false;
        self.schedule.ei_cycle = 0;
        self.schedule.cycles = 0;
        self.schedule.base_cycles = 0;
        self.schedule.restore_next();
        self.cpu_prefetch(0, false);
        self.cpu.clear_context();
        self.cpu.in_block = false;
        self.schedule.interrupts.reset();
        self.sha256.reset();
        self.usb.reset();
        self.usb.resume(&mut self.schedule);
        self.control.reset();
        self.backlight.reset();
        self.panel.hardware_reset(&mut self.schedule);
        self.spi.reset();
        self.uart.reset(&mut self.schedule);
        self.phase = Phase::Events;
    }

    pub fn key(&mut self, row: usize, column: usize, pressed: bool) {
        if self.keypad.key_event(row, column, pressed) {
            let signal = if row == 2 && column == 0 {
                SIGNAL_ON_KEY
            } else {
                SIGNAL_ANY_KEY
            };
            self.schedule.signals |= signal;
            self.schedule.restore_next();
        }
    }

    #[inline]
    pub(crate) fn process_pending_events(&mut self) {
        if self.schedule.event_due() {
            self.process_due_events();
        }
    }

    #[inline(never)]
    fn process_due_events(&mut self) {
        while self.schedule.event_due() {
            let event = self.schedule.take_next_event();
            self.handle_event(event);
        }
    }

    fn handle_event(&mut self, event: Event) {
        match event {
            Event::Second => self.lcd.process_dma(&mut self.schedule, &self.ram, 0),
            Event::Usb => self.usb.fired(&mut self.schedule, &mut self.ram),
            Event::Frame => {
                self.frames += 1;
                self.schedule.repeat(Event::Frame, 1);
            }
            Event::Watchdog => {
                let effect = self.watchdog.fired(&mut self.schedule);
                self.apply_watchdog_effect(effect);
            }
            Event::TimerDelay => self.timers.delay_fired(&mut self.schedule),
            Event::Timer1 | Event::Timer2 | Event::Timer3 => {
                self.timers.timer_fired(event, &mut self.schedule)
            }
            Event::OsTimer => {
                let speed = self.control.ports[0];
                self.timers.os_timer_fired(speed, &mut self.schedule);
            }
            Event::Keypad => self.keypad.scan_fired(&mut self.schedule),
            Event::Lcd => {
                self.lcd.process_dma(&mut self.schedule, &self.ram, 0);
                self.lcd.fired(&mut self.schedule);
            }
            Event::Rtc => self.rtc.fired(&mut self.schedule),
            Event::Spi => {
                self.spi.fired(&mut self.panel, &mut self.schedule);
                if self.panel.capture_pending {
                    self.panel.capture_pending = false;
                    let mut frame = vec![0; LCD_PIXELS];
                    self.lcd.render(&self.ram, &mut frame);
                    let madctl = self.panel.madctl;
                    self.panel.memory.capture(&frame, madctl);
                }
            }
            Event::Panel => self.panel.fired(&mut self.schedule),
            Event::Uart => self.uart.fired(&mut self.schedule),
        }
    }

    pub fn step(&mut self) -> bool {
        loop {
            match self.phase {
                Phase::Events => {
                    let signals = self.schedule.signals;
                    self.schedule.signals = 0;
                    if signals & SIGNAL_ON_KEY != 0
                        && self
                            .keypad
                            .on_key_check(&mut self.schedule, &mut self.control.off)
                    {
                        self.control.battery_status = BATTERY_STATUS_AFTER_WAKE;
                    }
                    if signals & SIGNAL_ANY_KEY != 0 {
                        self.keypad.any_key_check(&mut self.schedule);
                    }
                    self.process_pending_events();
                    if signals & SIGNAL_RESET != 0 {
                        self.reset();
                        self.debug.frames.clear();
                        self.debug.monitor.resets += 1;
                        if self.debug.break_on_reset {
                            self.debug.stop(StopReason::Reset);
                        }
                        self.phase = Phase::Top;
                        return true;
                    }
                    self.phase = Phase::Top;
                }
                Phase::Top => {
                    let schedule = &mut self.schedule;
                    if schedule.ei_pending && schedule.cycles >= schedule.ei_cycle {
                        schedule.ei_pending = false;
                        schedule.ief1 = true;
                        self.cpu.ief2 = true;
                    }
                    if self.schedule.nmi
                        || (self.schedule.ief1 && self.schedule.interrupts.pending())
                    {
                        if self.schedule.nmi {
                            self.debug.monitor.non_maskable_interrupts += 1;
                            if self.debug.break_on_nmi {
                                self.debug.stop(StopReason::NonMaskableInterrupt);
                            }
                        }
                        self.dispatch_interrupt();
                        self.phase = if self.schedule.cycles >= self.schedule.next {
                            Phase::Events
                        } else {
                            Phase::Inner
                        };
                        return true;
                    }
                    if self.cpu.halted {
                        self.halt();
                        self.phase = Phase::Events;
                        return false;
                    }
                    self.schedule.restore_next();
                    self.phase = if self.schedule.cycles >= self.schedule.next {
                        Phase::Events
                    } else {
                        Phase::Inner
                    };
                }
                Phase::Inner => {
                    let starting = !self.cpu.in_block && !self.cpu.suffix && self.cpu.prefix == 0;
                    if starting && self.debug_before_instruction() {
                        return false;
                    }
                    let address = self.cpu.pc;
                    let cycles = self.schedule.total_cycles();
                    if !self.execute_instruction() {
                        if self.cpu.in_block {
                            self.phase = Phase::Top;
                            continue;
                        }
                        self.phase = Phase::Events;
                        return false;
                    }
                    self.instructions += 1;
                    self.debug_after_instruction(
                        address,
                        self.schedule.total_cycles().saturating_sub(cycles),
                    );
                    self.phase = if self.schedule.cycles < self.schedule.next {
                        Phase::Inner
                    } else {
                        Phase::Top
                    };
                    return true;
                }
            }
        }
    }

    pub fn run_cycles(&mut self, cycles: u64) -> StopReason {
        self.run(RunLimit::cycles(cycles))
    }

    pub fn run_frame(&mut self) -> StopReason {
        self.run(RunLimit::frames(1))
    }

    pub fn render(&self, output: &mut [u32]) {
        if self.lcd.dma && self.lcd.scan_ready {
            self.lcd.render_scanned(output);
        } else {
            self.lcd.render(&self.ram, output);
        }
        if self.lcd.powered() {
            self.panel.present(output);
            self.backlight.dim(output);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looping_rom() -> Vec<u8> {
        vec![0x3E, 0x00, 0x3C, 0x18, 0xFD]
    }

    #[test]
    fn saved_state_continues_identically() {
        let mut calc = Calc::new(&looping_rom()).unwrap();
        calc.run_cycles(100_000);
        let saved = calc.save_state();
        let mut restored = Calc::load_state(&saved).unwrap();
        calc.run_cycles(250_000);
        restored.run_cycles(250_000);
        assert_eq!(calc.cpu.pc, restored.cpu.pc);
        assert_eq!(calc.cpu.a, restored.cpu.a);
        assert_eq!(
            calc.schedule.total_cycles(),
            restored.schedule.total_cycles()
        );
        assert_eq!(calc.save_state(), restored.save_state());
    }

    #[test]
    fn corrupted_states_are_rejected_without_panicking() {
        let calc = Calc::new(&looping_rom()).unwrap();
        let saved = calc.save_state();
        for length in (0..saved.len()).step_by(4099) {
            assert!(Calc::load_state(&saved[..length]).is_err());
        }
        let mut flipped = saved.clone();
        let last = flipped.len() - 1;
        flipped[last] ^= 0xFF;
        let _ = Calc::load_state(&flipped);
    }

    #[test]
    fn states_inside_an_invalid_block_instruction_are_rejected() {
        let mut calc = Calc::new(&looping_rom()).unwrap();
        calc.cpu.in_block = true;
        calc.cpu.block_opcode = 0x00;
        assert!(Calc::load_state(&calc.save_state()).is_err());
        calc.cpu.block_opcode = 0xB0;
        assert!(Calc::load_state(&calc.save_state()).is_ok());
    }

    #[test]
    fn states_with_cycles_far_past_the_current_second_are_rejected() {
        let mut calc = Calc::new(&looping_rom()).unwrap();
        calc.run_cycles(100_000);
        assert!(Calc::load_state(&calc.save_state()).is_ok());
        calc.schedule.cycles |= 0x12 << 56;
        assert!(Calc::load_state(&calc.save_state()).is_err());
    }

    #[test]
    fn run_limits_hold_when_the_program_keeps_resetting_the_calculator() {
        let output_every_port_from_de = [0xED, 0xBC];
        let mut calc = Calc::new(&output_every_port_from_de).unwrap();
        let start = calc.elapsed_cycles();
        assert_eq!(calc.run_cycles(200_000), StopReason::Limit);
        assert!(calc.resets > 0);
        assert!(calc.elapsed_cycles() - start >= 200_000);
        assert!(calc.schedule.total_cycles() < calc.elapsed_cycles());
    }
}
