use crate::{
    calc::Calc,
    coprocessor::{
        ArmMode, ArmStop, CLOCK_RATE, Coprocessor, ImageError, ResetCause, disassemble_arm,
    },
    debug::{Context, LogEntry, RunLimit, StopReason},
    disassembler::Kind,
    schedule::{BASE_RATE, Event},
    spi::SpiDevice,
};

const UNITS_PER_CYCLE: u64 = BASE_RATE / CLOCK_RATE;
const POWER_PORT: usize = 0x0C;
const POWER_OFF: u8 = 1 << 2;
const RESET_PORT: usize = 0x0C;
const RESET_LINE: u8 = 1 << 6;
const ROUTE_PORT: usize = 0x09;
const ROUTE_TO_COPROCESSOR: u8 = 1 << 4;

impl Calc {
    pub(crate) fn attach_coprocessor(&mut self) {
        let mut chip = Box::new(Coprocessor::new());
        chip.synced = self.schedule.now_timestamp();
        self.coprocessor = Some(chip);
        self.coprocessor_lines_changed();
    }

    pub fn detach_coprocessor(&mut self) {
        self.coprocessor = None;
        self.uart.set_linked(false, &mut self.schedule);
        self.route_spi();
    }

    pub(crate) fn sync_coprocessor(&mut self) {
        self.sync_coprocessor_until(self.schedule.now_timestamp());
    }

    pub(crate) fn sync_coprocessor_until(&mut self, now: u64) {
        let Some(chip) = &mut self.coprocessor else {
            return;
        };
        let elapsed = now.saturating_sub(chip.synced) / UNITS_PER_CYCLE;
        chip.synced += elapsed * UNITS_PER_CYCLE;
        if chip.held() {
            chip.due = chip.cycles;
            return;
        }
        chip.due += elapsed;
        while let Some(chip) = &mut self.coprocessor
            && !chip.paused
            && let Some(stop) = chip.run_to(chip.due)
        {
            self.coprocessor_stopped(stop);
        }
    }

    fn coprocessor_stopped(&mut self, stop: ArmStop) {
        let fires = match stop {
            ArmStop::Breakpoint { id, address } => self.arm_breakpoint_fires(
                id,
                Context {
                    address,
                    ..Context::default()
                },
            ),
            ArmStop::Watchpoint {
                id, address, value, ..
            } => self.arm_breakpoint_fires(
                id,
                Context {
                    address,
                    value,
                    hits: 0,
                },
            ),
            _ => true,
        };
        let Some(chip) = &mut self.coprocessor else {
            return;
        };
        if !fires {
            if matches!(stop, ArmStop::Breakpoint { .. }) {
                chip.debug.resume_from(chip.cpu.pc);
            }
            return;
        }
        chip.debug.drop_pending();
        chip.paused = true;
        if self.debug.pending.is_some() {
            chip.debug.undelivered = Some(stop);
        } else {
            self.debug.stop(StopReason::Arm(stop));
        }
    }

    fn arm_breakpoint_fires(&mut self, id: u32, mut context: Context) -> bool {
        let Some(chip) = &self.coprocessor else {
            return false;
        };
        let Some(point) = chip.debug.breakpoints().iter().find(|point| point.id == id) else {
            return false;
        };
        context.hits = point.hits + 1;
        if let Some(condition) = &point.condition
            && condition.evaluate(self, context) == 0
        {
            return false;
        }
        let text = point
            .log
            .as_ref()
            .map(|template| template.render(self, context));
        let target = point.hit_target;
        let pc = chip.cpu.pc;
        if let Some(chip) = &mut self.coprocessor
            && let Some(point) = chip.debug.breakpoint_mut(id)
        {
            point.hits = context.hits;
        }
        if let Some(text) = text {
            let cycles = self.schedule.total_cycles();
            self.debug.push_log(LogEntry {
                breakpoint: id,
                arm: true,
                pc,
                cycles,
                text,
            });
            return false;
        }
        context.hits >= target
    }

    pub(crate) fn resume_coprocessor(&mut self) {
        let Some(chip) = &mut self.coprocessor else {
            return;
        };
        if std::mem::take(&mut chip.paused) {
            chip.debug.resume_from(chip.cpu.pc);
        }
        if let Some(stop) = chip.debug.undelivered.take() {
            chip.paused = true;
            self.debug.stop(StopReason::Arm(stop));
        }
    }

    pub(crate) fn coprocessor_lines_changed(&mut self) {
        let power_off = self.control.ports[POWER_PORT] & POWER_OFF != 0;
        let reset_line = self.protected_ports[RESET_PORT] & RESET_LINE != 0;
        if self
            .coprocessor
            .as_ref()
            .is_none_or(|chip| !chip.lines_differ(power_off, reset_line))
        {
            return;
        }
        self.sync_coprocessor();
        if let Some(chip) = &mut self.coprocessor {
            chip.set_lines(power_off, reset_line);
            self.uart.set_linked(!chip.held(), &mut self.schedule);
        }
    }

    pub(crate) fn reset_coprocessor_with_calculator(&mut self) {
        self.spi_to_coprocessor = false;
        let now = self.schedule.now_timestamp();
        if let Some(chip) = &mut self.coprocessor {
            chip.synced = now;
            chip.due = chip.cycles;
            chip.select(false);
            chip.reset(ResetCause::Power);
            self.uart.set_linked(!chip.held(), &mut self.schedule);
        }
        self.coprocessor_lines_changed();
    }

    pub(crate) fn route_spi(&mut self) {
        let routed = self.coprocessor.is_some()
            && self.control.ports[ROUTE_PORT] & ROUTE_TO_COPROCESSOR != 0;
        if routed == self.spi_to_coprocessor {
            return;
        }
        self.spi.selected = false;
        self.forward_select();
        self.spi_to_coprocessor = routed;
        self.spi.update(&mut self.schedule);
        self.forward_select();
    }

    pub(crate) fn forward_select(&mut self) {
        if !self.spi_to_coprocessor {
            return;
        }
        let selected = self.spi.selected;
        if self
            .coprocessor
            .as_ref()
            .is_some_and(|chip| chip.selected() != selected)
        {
            self.sync_coprocessor();
            if let Some(chip) = &mut self.coprocessor {
                chip.select(selected);
            }
        }
    }

    pub(crate) fn spi_fired(&mut self) {
        if self.spi_to_coprocessor {
            self.sync_coprocessor_until(self.schedule.timestamp_of(Event::Spi));
            if let Some(chip) = &mut self.coprocessor {
                self.spi
                    .fired(&mut SpiDevice::Coprocessor(chip), &mut self.schedule);
                return;
            }
        }
        self.spi
            .fired(&mut SpiDevice::Panel(&mut self.panel), &mut self.schedule);
    }

    pub(crate) fn uart_fired(&mut self) {
        self.sync_coprocessor_until(self.schedule.timestamp_of(Event::Uart));
        let chip = self.coprocessor.as_deref_mut().filter(|chip| !chip.held());
        self.uart.fired(chip, &mut self.schedule);
    }

    pub fn load_arm_firmware(&mut self, image: &[u8]) -> Result<(), ImageError> {
        self.sync_coprocessor();
        let chip = self.coprocessor.as_mut().ok_or(ImageError::NoCoprocessor)?;
        chip.install(image)
    }

    pub fn reset_arm(&mut self) -> bool {
        self.sync_coprocessor();
        let Some(chip) = &mut self.coprocessor else {
            return false;
        };
        chip.paused = false;
        chip.reset(ResetCause::External);
        true
    }

    pub fn step_arm(&mut self, count: u64, limit: RunLimit) -> StopReason {
        let Some(chip) = &mut self.coprocessor else {
            return StopReason::Limit;
        };
        if !matches!(chip.mode(), ArmMode::Running | ArmMode::Sleeping) {
            return StopReason::Limit;
        }
        chip.debug.steps_left = Some(count.max(1));
        let reason = self.run(limit);
        if let Some(chip) = &mut self.coprocessor {
            chip.debug.steps_left = None;
        }
        reason
    }

    pub fn run_arm_to(&mut self, address: u32, limit: RunLimit) -> StopReason {
        if let Some(chip) = &mut self.coprocessor {
            chip.debug.add_temporary(address & !1);
        }
        let reason = self.run(limit);
        match reason {
            StopReason::Arm(ArmStop::Breakpoint { address: hit, .. }) if hit == address & !1 => {
                StopReason::Arm(ArmStop::Step)
            }
            other => other,
        }
    }

    pub fn step_arm_over(&mut self, limit: RunLimit) -> StopReason {
        let Some(chip) = &self.coprocessor else {
            return StopReason::Limit;
        };
        let read = |address| chip.peek_half(address);
        let instruction = disassemble_arm(&read, chip.cpu.pc);
        if matches!(instruction.kind, Kind::Call(_)) {
            let next = instruction.address + u32::from(instruction.length);
            return self.run_arm_to(next, limit);
        }
        self.step_arm(1, limit)
    }

    pub fn step_arm_out(&mut self, limit: RunLimit) -> StopReason {
        let target = self
            .coprocessor
            .as_ref()
            .and_then(|chip| chip.debug.frames.last())
            .map(|frame| frame.return_address);
        match target {
            Some(target) => self.run_arm_to(target, limit),
            None => self.step_arm(1, limit),
        }
    }
}

#[cfg(test)]
mod tests;
