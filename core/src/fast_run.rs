use crate::{
    calc::{Calc, Phase},
    debug::{Access, RunLimit},
};

pub(crate) struct RunBounds {
    start_cycles: u64,
    cycles: Option<u64>,
    instructions_end: u64,
    frames_end: u64,
}

impl RunBounds {
    pub(crate) fn new(calc: &Calc, limit: RunLimit) -> RunBounds {
        RunBounds {
            start_cycles: calc.elapsed_cycles(),
            cycles: limit.cycles,
            instructions_end: limit
                .instructions
                .map_or(u64::MAX, |count| calc.instructions.saturating_add(count)),
            frames_end: limit
                .frames
                .map_or(u64::MAX, |count| calc.frames.saturating_add(count)),
        }
    }

    #[inline]
    pub(crate) fn reached(&self, calc: &Calc) -> bool {
        calc.instructions >= self.instructions_end
            || calc.frames >= self.frames_end
            || self.cycles.is_some_and(|cycles| {
                calc.elapsed_cycles().wrapping_sub(self.start_cycles) >= cycles
            })
    }
}

impl Calc {
    pub(crate) fn run_unwatched(&mut self, bounds: &RunBounds) {
        loop {
            if !self.cpu.in_block && !self.cpu.suffix && self.cpu.prefix == 0 {
                self.debug.resume_address = None;
            }
            let address = self.cpu.pc;
            let cycles = self.schedule.total_cycles();
            if !self.execute_instruction() {
                if self.cpu.in_block {
                    self.phase = Phase::Top;
                    self.step();
                } else {
                    self.phase = Phase::Events;
                }
                return;
            }
            self.instructions += 1;
            self.debug
                .record(address, self.schedule.total_cycles().saturating_sub(cycles));
            if self.schedule.cycles >= self.schedule.next {
                self.phase = Phase::Top;
                return;
            }
            if self.debug.pending.is_some()
                || self.debug.basic_moved
                || self.debug.armed(Access::Execute)
                || bounds.reached(self)
            {
                return;
            }
        }
    }
}
