use crate::{
    basic_debug::{BASIC_CURRENT, BASIC_POINTER_BYTES},
    calc::{Calc, Phase},
    debug::{
        Access, AccessMask, Context, Expression, Frame, FrameKind, LogEntry, SoftwareCommand,
        StopReason,
    },
    fast_run::RunBounds,
};

const CONSOLE_OUTPUT: u32 = 0xFB_0000;
const CONSOLE_ERRORS: u32 = 0xFC_0000;
const CONSOLE_CONTROL: u32 = 0xFD_0000;
const CONSOLE_SIZE: u32 = 0x1000;
const COMMAND_ADDRESS: u32 = 0xFF_FFFF;
const CLEAR_CONSOLE: u8 = 1;
const RAM_START: u32 = 0xD0_0000;
const BOOT_CODE_END: u32 = 0x02_0000;
const COMMAND_ABORT: u8 = 0;
const COMMAND_DEBUGGER: u8 = 1;
const COMMAND_SET_BREAKPOINT: u8 = 2;
const COMMAND_REMOVE_BREAKPOINT: u8 = 3;
const COMMAND_READ_WATCH: u8 = 4;
const COMMAND_WRITE_WATCH: u8 = 5;
const COMMAND_READ_WRITE_WATCH: u8 = 6;
const COMMAND_REMOVE_WATCH: u8 = 7;
const COMMAND_REMOVE_ALL_BREAKPOINTS: u8 = 8;
const COMMAND_REMOVE_ALL_WATCHES: u8 = 9;
const COMMAND_EMPTY_WATCH: u8 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunLimit {
    pub cycles: Option<u64>,
    pub instructions: Option<u64>,
    pub frames: Option<u64>,
}

impl RunLimit {
    pub fn cycles(cycles: u64) -> RunLimit {
        RunLimit {
            cycles: Some(cycles),
            ..RunLimit::default()
        }
    }

    pub fn instructions(instructions: u64) -> RunLimit {
        RunLimit {
            instructions: Some(instructions),
            ..RunLimit::default()
        }
    }

    pub fn frames(frames: u64) -> RunLimit {
        RunLimit {
            frames: Some(frames),
            ..RunLimit::default()
        }
    }
}

impl Calc {
    fn stack_address(&self) -> u32 {
        if self.cpu.long_data {
            self.cpu.spl
        } else {
            u32::from(self.cpu.mbase) << 16 | u32::from(self.cpu.sps)
        }
    }

    pub(crate) fn debug_before_instruction(&mut self) -> bool {
        let pc = self.cpu.pc;
        if self.debug.resume_address.take() == Some(pc) {
            return false;
        }
        if self.debug.armed(Access::Execute)
            && let Some(id) = self.debug.hit(pc, Access::Execute)
            && self.breakpoint_fires(
                id,
                Context {
                    address: pc,
                    ..Context::default()
                },
            )
        {
            self.debug.stop(StopReason::Breakpoint { id, address: pc });
            return true;
        }
        false
    }

    fn breakpoint_fires(&mut self, id: u32, mut context: Context) -> bool {
        self.sync_coprocessor();
        let Some(index) = self
            .debug
            .breakpoints
            .iter()
            .position(|breakpoint| breakpoint.id == id)
        else {
            return false;
        };
        let breakpoint = &self.debug.breakpoints[index];
        context.hits = breakpoint.hits + 1;
        if let Some(condition) = &breakpoint.condition
            && condition.evaluate(self, context) == 0
        {
            return false;
        }
        let text = breakpoint
            .log
            .as_ref()
            .map(|template| template.render(self, context));
        let target = breakpoint.hit_target;
        self.debug.breakpoints[index].hits = context.hits;
        if let Some(text) = text {
            let entry = LogEntry {
                breakpoint: id,
                arm: false,
                pc: self.cpu.pc,
                cycles: self.schedule.total_cycles(),
                text,
            };
            self.debug.push_log(entry);
            return false;
        }
        context.hits >= target
    }

    pub fn evaluate(&self, expression: &Expression) -> i64 {
        expression.evaluate(self, Context::default())
    }

    pub fn run_until(&mut self, expression: Expression, limit: RunLimit) -> StopReason {
        self.debug.set_stop_condition(Some(expression));
        let reason = self.run(limit);
        self.debug.set_stop_condition(None);
        reason
    }

    pub(crate) fn debug_after_instruction(&mut self, address: u32, cycles: u64) {
        self.debug.record(address, cycles);
        if self.debug.counting() {
            self.debug.count_execution(address, cycles);
        }
    }

    #[inline(never)]
    pub(crate) fn debug_read(&mut self, address: u32, value: u8) {
        if let Some(id) = self.debug.hit(address, Access::Read)
            && self.breakpoint_fires(
                id,
                Context {
                    hits: 0,
                    value: u32::from(value),
                    address,
                },
            )
        {
            self.debug.stop(StopReason::Watchpoint {
                id,
                address,
                access: Access::Read,
                value,
            });
        }
    }

    #[inline(never)]
    pub(crate) fn debug_write(&mut self, address: u32, value: u8) {
        if self.debug.armed(Access::Write)
            && let Some(id) = self.debug.hit(address, Access::Write)
            && self.breakpoint_fires(
                id,
                Context {
                    hits: 0,
                    value: u32::from(value),
                    address,
                },
            )
        {
            self.debug.stop(StopReason::Watchpoint {
                id,
                address,
                access: Access::Write,
                value,
            });
        }
        if !self.debug.basic_breakpoints.is_empty()
            && (BASIC_CURRENT..BASIC_CURRENT + BASIC_POINTER_BYTES).contains(&address)
        {
            self.debug.basic_moved = true;
        }
        if !self.debug.soft_commands || address < CONSOLE_OUTPUT {
            return;
        }
        if (CONSOLE_OUTPUT..CONSOLE_OUTPUT + CONSOLE_SIZE).contains(&address) {
            self.debug.console_byte(false, value);
        } else if (CONSOLE_ERRORS..CONSOLE_ERRORS + CONSOLE_SIZE).contains(&address) {
            self.debug.console_byte(true, value);
        } else if address == CONSOLE_CONTROL && value == CLEAR_CONSOLE {
            self.debug.console.output.clear();
            self.debug.console.errors.clear();
            self.debug.console.cleared += 1;
        } else if address == COMMAND_ADDRESS {
            self.software_command(value);
        }
    }

    fn software_command(&mut self, command: u8) {
        let address = self.cpu.de;
        let length = self.cpu.bc & 0xFF;
        let end = address.wrapping_add(length.saturating_sub(1));
        let watch = |read, write| AccessMask {
            read,
            write,
            execute: false,
        };
        match command {
            COMMAND_ABORT => self
                .debug
                .stop(StopReason::Software(SoftwareCommand::Abort)),
            COMMAND_DEBUGGER => self
                .debug
                .stop(StopReason::Software(SoftwareCommand::Debugger)),
            COMMAND_SET_BREAKPOINT => {
                self.debug
                    .add_breakpoint(address, address, AccessMask::EXECUTE);
            }
            COMMAND_REMOVE_BREAKPOINT => self
                .debug
                .remove_breakpoints_at(address, AccessMask::EXECUTE),
            COMMAND_READ_WATCH
            | COMMAND_WRITE_WATCH
            | COMMAND_READ_WRITE_WATCH
            | COMMAND_EMPTY_WATCH => {
                for mask in [
                    watch(true, false),
                    watch(false, true),
                    watch(true, true),
                    watch(false, false),
                ] {
                    self.debug.remove_breakpoints_at(address, mask);
                }
                let mask = match command {
                    COMMAND_READ_WATCH => watch(true, false),
                    COMMAND_WRITE_WATCH => watch(false, true),
                    COMMAND_READ_WRITE_WATCH => watch(true, true),
                    _ => watch(false, false),
                };
                if length > 0 {
                    self.debug.add_breakpoint(address, end, mask);
                }
            }
            COMMAND_REMOVE_WATCH => {
                for mask in [
                    watch(true, false),
                    watch(false, true),
                    watch(true, true),
                    watch(false, false),
                ] {
                    self.debug.remove_breakpoints_at(address, mask);
                }
            }
            COMMAND_REMOVE_ALL_BREAKPOINTS => self.debug.clear_breakpoints(AccessMask::EXECUTE),
            COMMAND_REMOVE_ALL_WATCHES => self.debug.clear_breakpoints(watch(true, true)),
            other => self
                .debug
                .stop(StopReason::Software(SoftwareCommand::Other(other))),
        }
    }

    #[inline(never)]
    pub(crate) fn debug_port_read(&mut self, port: u16, value: u8) {
        if let Some(watch) = self.debug.port(port)
            && watch.read
        {
            self.debug.stop(StopReason::Port {
                port,
                access: Access::Read,
                value,
            });
        }
    }

    #[inline(never)]
    pub(crate) fn debug_port_write(&mut self, port: u16, value: u8) -> bool {
        let Some(watch) = self.debug.port(port) else {
            return false;
        };
        if watch.write {
            self.debug.stop(StopReason::Port {
                port,
                access: Access::Write,
                value,
            });
        }
        watch.freeze
    }

    pub(crate) fn debug_call(&mut self, kind: FrameKind, return_address: u32) {
        let stack = self.stack_address();
        let target = self.cpu.pc;
        if return_address >= RAM_START
            && target < BOOT_CODE_END
            && kind != FrameKind::Interrupt
            && kind != FrameKind::NonMaskable
        {
            self.debug.monitor.boot_calls_from_ram += 1;
        }
        self.debug.push_frame(Frame {
            kind,
            return_address,
            target,
            stack,
        });
    }

    pub(crate) fn debug_return(&mut self) {
        let stack = self.stack_address();
        let mask = if self.cpu.long_data {
            0xFF_FFFF
        } else {
            0xFFFF
        };
        self.debug.unwind(stack, mask);
    }

    fn run_next(&mut self, bounds: &RunBounds, unwatched: bool, lockstep: bool) {
        if unwatched && self.phase == Phase::Inner && !self.debug.armed(Access::Execute) {
            self.run_unwatched(bounds);
            return;
        }
        self.step();
        if lockstep {
            self.sync_coprocessor();
        }
    }

    pub fn run(&mut self, limit: RunLimit) -> StopReason {
        let bounds = RunBounds::new(self, limit);
        let lockstep = self
            .coprocessor
            .as_ref()
            .is_some_and(|chip| chip.debug.armed() || self.debug.until.is_some());
        let unwatched = self.debug.until.is_none() && !self.debug.counting() && !lockstep;
        self.debug.pending = None;
        self.debug.resume_address = Some(self.cpu.pc);
        self.resume_coprocessor();
        if lockstep {
            self.sync_coprocessor();
        }
        loop {
            if self.debug.pending.is_none() {
                self.run_next(&bounds, unwatched, lockstep);
            }
            if self.debug.basic_moved {
                self.debug.basic_moved = false;
                self.check_basic_breakpoints();
            }
            if let Some(until) = &self.debug.until
                && until.evaluate(self, Context::default()) != 0
            {
                self.debug.stop(StopReason::Condition);
            }
            let limited = bounds.reached(self);
            if limited || self.debug.pending.is_some() {
                self.sync_coprocessor();
                self.remove_temporary_breakpoints();
                return self.debug.pending.take().unwrap_or(StopReason::Limit);
            }
        }
    }

    fn remove_temporary_breakpoints(&mut self) {
        self.debug.remove_temporary();
        if let Some(chip) = &mut self.coprocessor {
            chip.debug.remove_temporary();
        }
    }

    pub fn step_instruction(&mut self) -> StopReason {
        match self.run(RunLimit {
            instructions: Some(1),
            ..RunLimit::default()
        }) {
            StopReason::Limit => StopReason::Step,
            other => other,
        }
    }

    pub fn step_over(&mut self, limit: RunLimit) -> StopReason {
        let depth = self.debug.frames.len();
        let first = self.step_instruction();
        if first != StopReason::Step || self.debug.frames.len() <= depth {
            return first;
        }
        self.run_until_depth(depth, limit)
    }

    pub fn step_out(&mut self, limit: RunLimit) -> StopReason {
        let depth = self.debug.frames.len();
        if depth == 0 {
            return self.step_instruction();
        }
        self.run_until_depth(depth - 1, limit)
    }

    fn run_until_depth(&mut self, depth: usize, limit: RunLimit) -> StopReason {
        let start_cycles = self.elapsed_cycles();
        loop {
            let reason = self.step_instruction();
            if reason != StopReason::Step {
                return reason;
            }
            if self.debug.frames.len() <= depth {
                return StopReason::Step;
            }
            if limit
                .cycles
                .is_some_and(|cycles| self.elapsed_cycles().wrapping_sub(start_cycles) >= cycles)
            {
                return StopReason::Limit;
            }
        }
    }

    pub fn run_to(&mut self, address: u32, limit: RunLimit) -> StopReason {
        self.debug.add_temporary(address);
        match self.run(limit) {
            StopReason::Breakpoint { address: hit, .. } if hit == address & 0xFF_FFFF => {
                StopReason::Step
            }
            other => other,
        }
    }

    pub fn jump(&mut self, address: u32, adl: bool) {
        self.cpu.in_block = false;
        self.cpu.halted = false;
        self.cpu_prefetch(address, adl);
        self.cpu.clear_context();
        if self.phase == Phase::Inner && self.schedule.cycles >= self.schedule.next {
            self.phase = Phase::Top;
        }
    }

    pub fn interrupt_run(&mut self) {
        self.debug.stop(StopReason::Interrupted);
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        calc::Calc,
        debug::{AccessMask, Expression, RunLimit, StopReason, Template},
        disassembler::Symbols,
    };

    const COUNTING_LOOP: [u8; 5] = [0x3E, 0x00, 0x3C, 0x18, 0xFD];
    const INCREMENT: u32 = 0x02;

    fn expression(text: &str) -> Expression {
        Expression::parse(text, &Symbols::new()).unwrap()
    }

    #[test]
    fn conditional_breakpoints_stop_only_when_true() {
        let mut calc = calc_with(&COUNTING_LOOP);
        let id = calc
            .debug
            .add_breakpoint(INCREMENT, INCREMENT, AccessMask::EXECUTE);
        calc.debug.set_condition(id, Some(expression("a == 5")));
        assert_eq!(
            calc.run(RunLimit::cycles(10_000)),
            StopReason::Breakpoint {
                id,
                address: INCREMENT
            }
        );
        assert_eq!(calc.cpu.a, 5);
        assert_eq!(calc.debug.breakpoints()[0].hits, 1);
    }

    #[test]
    fn hit_targets_skip_the_first_hits() {
        let mut calc = calc_with(&COUNTING_LOOP);
        let id = calc
            .debug
            .add_breakpoint(INCREMENT, INCREMENT, AccessMask::EXECUTE);
        calc.debug.set_hit_target(id, 3);
        calc.run(RunLimit::cycles(10_000));
        assert_eq!(calc.cpu.a, 2);
    }

    #[test]
    fn logpoints_record_without_stopping() {
        let mut calc = calc_with(&COUNTING_LOOP);
        let id = calc
            .debug
            .add_breakpoint(INCREMENT, INCREMENT, AccessMask::EXECUTE);
        let template = Template::parse("a={a} hit {hits}", &Symbols::new()).unwrap();
        calc.debug.set_log(id, Some(template));
        assert_eq!(calc.run(RunLimit::instructions(7)), StopReason::Limit);
        let texts: Vec<String> = calc
            .debug
            .take_log()
            .into_iter()
            .map(|entry| entry.text)
            .collect();
        assert_eq!(texts, ["a=0 hit 1", "a=1 hit 2", "a=2 hit 3"]);
        assert!(calc.debug.log().is_empty());
    }

    #[test]
    fn run_until_stops_when_the_expression_turns_true() {
        let mut calc = calc_with(&COUNTING_LOOP);
        assert_eq!(
            calc.run_until(expression("a == 9"), RunLimit::cycles(10_000)),
            StopReason::Condition
        );
        assert_eq!(calc.cpu.a, 9);
        assert_eq!(calc.evaluate(&expression("a * 2")), 18);
        assert_eq!(calc.run(RunLimit::instructions(2)), StopReason::Limit);
    }

    #[test]
    fn watchpoint_conditions_see_the_value() {
        let mut calc = calc_with(&[0x3E, 0x01, 0x5B, 0x32, 0x10, 0x00, 0xD0, 0x3C, 0x18, 0xF8]);
        let id = calc.debug.add_breakpoint(
            0xD0_0010,
            0xD0_0010,
            AccessMask {
                write: true,
                ..AccessMask::default()
            },
        );
        calc.debug
            .set_condition(id, Some(expression("value == 4 && address == $D00010")));
        assert!(matches!(
            calc.run(RunLimit::cycles(10_000)),
            StopReason::Watchpoint { value: 4, .. }
        ));
    }

    fn calc_with(program: &[u8]) -> Calc {
        let mut rom = vec![0xFF; 0x100];
        rom[..program.len()].copy_from_slice(program);
        Calc::new(&rom).unwrap()
    }

    const CALL_PROGRAM: [u8; 35] = [
        0x5B, 0x31, 0x00, 0xA8, 0xD1, 0x5B, 0xC3, 0x0A, 0x00, 0x00, 0xCD, 0x20, 0x00, 0x00, 0x18,
        0xFE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x3E, 0x05, 0xC9,
    ];

    #[test]
    fn breakpoint_stops_before_execution_and_step_out_returns() {
        let mut calc = calc_with(&CALL_PROGRAM);
        let id = calc.debug.add_breakpoint(0x20, 0x20, AccessMask::EXECUTE);
        assert_eq!(
            calc.run(RunLimit::cycles(10_000)),
            StopReason::Breakpoint { id, address: 0x20 }
        );
        assert_eq!(calc.debug.frames.len(), 1);
        assert_eq!(calc.step_out(RunLimit::cycles(10_000)), StopReason::Step);
        assert_eq!(calc.cpu.pc, 0x0E);
        assert_eq!(calc.cpu.a, 0x05);
    }

    #[test]
    fn step_over_skips_the_called_routine() {
        let mut calc = calc_with(&CALL_PROGRAM);
        assert_eq!(
            calc.run_to(0x0A, RunLimit::cycles(10_000)),
            StopReason::Step
        );
        assert_eq!(calc.step_over(RunLimit::cycles(10_000)), StopReason::Step);
        assert_eq!(calc.cpu.pc, 0x0E);
        assert!(calc.debug.frames.is_empty());
    }

    #[test]
    fn console_writes_collect_text() {
        let mut calc = calc_with(&[
            0x3E, b'H', 0x5B, 0x32, 0x00, 0x00, 0xFB, 0x3E, b'I', 0x5B, 0x32, 0x00, 0x00, 0xFB,
            0x18, 0xFE,
        ]);
        calc.run(RunLimit::cycles(10_000));
        assert_eq!(calc.debug.take_console().output, b"HI");
    }

    #[test]
    fn write_watchpoint_reports_value() {
        let mut calc = calc_with(&[0x3E, 0x2A, 0x5B, 0x32, 0x10, 0x00, 0xD0, 0x18, 0xFE]);
        let id = calc.debug.add_breakpoint(
            0xD0_0010,
            0xD0_0010,
            AccessMask {
                write: true,
                ..AccessMask::default()
            },
        );
        assert_eq!(
            calc.run(RunLimit::cycles(10_000)),
            StopReason::Watchpoint {
                id,
                address: 0xD0_0010,
                access: crate::debug::Access::Write,
                value: 0x2A
            }
        );
    }
}
