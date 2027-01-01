mod expression;
mod log;
mod run;

pub use expression::{Context, Expression, ExpressionError};
pub use log::{LogEntry, Template};
pub use run::RunLimit;

use std::collections::VecDeque;

use crate::{
    basic_debug::{BASIC_CURRENT, BasicBreakpoint},
    coprocessor::ArmStop,
};

const ADDRESS_MASK: u32 = 0xFF_FFFF;
const PAGE_SHIFT: u32 = 12;
const PAGE_COUNT: usize = 1 << (24 - PAGE_SHIFT);
const PAGE_WORDS: usize = PAGE_COUNT / 64;
const MAX_CALL_DEPTH: usize = 512;
const MAX_CONSOLE_BYTES: usize = 1 << 20;
const PROFILE_SHIFT: u32 = 4;
pub const HISTORY_SIZE: usize = 256;
pub const MAX_LOG_ENTRIES: usize = 10_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Access {
    Read,
    Write,
    Execute,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct AccessMask {
    pub read: bool,
    pub write: bool,
    pub execute: bool,
}

impl AccessMask {
    pub const EXECUTE: AccessMask = AccessMask {
        read: false,
        write: false,
        execute: true,
    };

    fn allows(self, access: Access) -> bool {
        match access {
            Access::Read => self.read,
            Access::Write => self.write,
            Access::Execute => self.execute,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Breakpoint {
    pub id: u32,
    pub start: u32,
    pub end: u32,
    pub mask: AccessMask,
    pub enabled: bool,
    pub hits: u64,
    pub temporary: bool,
    pub condition: Option<Expression>,
    pub log: Option<Template>,
    pub hit_target: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct PortWatch {
    pub read: bool,
    pub write: bool,
    pub freeze: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameKind {
    Call,
    Restart,
    Interrupt,
    NonMaskable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub kind: FrameKind,
    pub return_address: u32,
    pub target: u32,
    pub stack: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoftwareCommand {
    Abort,
    Debugger,
    Other(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    Limit,
    Breakpoint {
        id: u32,
        address: u32,
    },
    Watchpoint {
        id: u32,
        address: u32,
        access: Access,
        value: u8,
    },
    Port {
        port: u16,
        access: Access,
        value: u8,
    },
    Step,
    Condition,
    BasicBreakpoint {
        line: usize,
    },
    Reset,
    NonMaskableInterrupt,
    Software(SoftwareCommand),
    Interrupted,
    Arm(ArmStop),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Monitor {
    pub resets: u64,
    pub non_maskable_interrupts: u64,
    pub traps: u64,
    pub flash_unlocks: u64,
    pub flash_writes: u64,
    pub protected_port_writes: u64,
    pub boot_calls_from_ram: u64,
    pub privilege_violations: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Console {
    pub output: Vec<u8>,
    pub errors: Vec<u8>,
    pub cleared: u64,
}

#[derive(Clone, Debug)]
pub struct Debugger {
    breakpoints: Vec<Breakpoint>,
    pages: [Vec<u64>; 3],
    armed: [bool; 3],
    ports: Vec<(u16, PortWatch)>,
    next_id: u32,
    pub(crate) pending: Option<StopReason>,
    pub(crate) resume_address: Option<u32>,
    pub frames: Vec<Frame>,
    pub console: Console,
    pub monitor: Monitor,
    pub break_on_reset: bool,
    pub break_on_nmi: bool,
    pub soft_commands: bool,
    hit_counters: Vec<(u32, u64)>,
    profile: Option<Vec<u64>>,
    cycle_mark: u64,
    history: [(u32, u64); HISTORY_SIZE],
    history_count: u64,
    pub(crate) basic_breakpoints: Vec<BasicBreakpoint>,
    pub(crate) basic_moved: bool,
    pub(crate) basic_previous_line: Option<usize>,
    pub(crate) basic_cursor: Option<(u32, u32, usize)>,
    pub(crate) until: Option<Expression>,
    log: VecDeque<LogEntry>,
    dropped_log_entries: u64,
}

fn page_of(address: u32) -> usize {
    ((address & ADDRESS_MASK) >> PAGE_SHIFT) as usize
}

fn access_index(access: Access) -> usize {
    match access {
        Access::Read => 0,
        Access::Write => 1,
        Access::Execute => 2,
    }
}

impl Debugger {
    pub fn new() -> Debugger {
        Debugger {
            breakpoints: Vec::new(),
            pages: [
                vec![0; PAGE_WORDS],
                vec![0; PAGE_WORDS],
                vec![0; PAGE_WORDS],
            ],
            armed: [false; 3],
            ports: Vec::new(),
            next_id: 1,
            pending: None,
            resume_address: None,
            frames: Vec::new(),
            console: Console::default(),
            monitor: Monitor::default(),
            break_on_reset: false,
            break_on_nmi: false,
            soft_commands: true,
            hit_counters: Vec::new(),
            profile: None,
            cycle_mark: 0,
            history: [(0, 0); HISTORY_SIZE],
            history_count: 0,
            basic_breakpoints: Vec::new(),
            basic_moved: false,
            basic_previous_line: None,
            basic_cursor: None,
            until: None,
            log: VecDeque::new(),
            dropped_log_entries: 0,
        }
    }

    pub(crate) fn rebuild_pages(&mut self) {
        for (index, pages) in self.pages.iter_mut().enumerate() {
            pages.fill(0);
            self.armed[index] = false;
        }
        for breakpoint in self
            .breakpoints
            .iter()
            .filter(|breakpoint| breakpoint.enabled)
        {
            for access in [Access::Read, Access::Write, Access::Execute] {
                if !breakpoint.mask.allows(access) {
                    continue;
                }
                let index = access_index(access);
                self.armed[index] = true;
                for page in page_of(breakpoint.start)..=page_of(breakpoint.end) {
                    self.pages[index][page / 64] |= 1 << (page % 64);
                }
            }
        }
        if !self.basic_breakpoints.is_empty() {
            let index = access_index(Access::Write);
            let page = page_of(BASIC_CURRENT);
            self.armed[index] = true;
            self.pages[index][page / 64] |= 1 << (page % 64);
        }
    }

    pub fn add_breakpoint(&mut self, start: u32, end: u32, mask: AccessMask) -> u32 {
        self.add(start, end, mask, false)
    }

    pub(crate) fn add_temporary(&mut self, address: u32) -> u32 {
        self.add(address, address, AccessMask::EXECUTE, true)
    }

    fn add(&mut self, start: u32, end: u32, mask: AccessMask, temporary: bool) -> u32 {
        let start = start & ADDRESS_MASK;
        let end = (end & ADDRESS_MASK).max(start);
        let id = self.next_id;
        self.next_id += 1;
        self.breakpoints.push(Breakpoint {
            id,
            start,
            end,
            mask,
            enabled: true,
            hits: 0,
            temporary,
            condition: None,
            log: None,
            hit_target: 0,
        });
        self.rebuild_pages();
        id
    }

    pub fn remove_breakpoint(&mut self, id: u32) -> bool {
        let before = self.breakpoints.len();
        self.breakpoints.retain(|breakpoint| breakpoint.id != id);
        self.rebuild_pages();
        before != self.breakpoints.len()
    }

    pub fn remove_breakpoints_at(&mut self, address: u32, mask: AccessMask) {
        let address = address & ADDRESS_MASK;
        self.breakpoints
            .retain(|breakpoint| !(breakpoint.start == address && breakpoint.mask == mask));
        self.rebuild_pages();
    }

    pub fn clear_breakpoints(&mut self, mask: AccessMask) {
        self.breakpoints.retain(|breakpoint| {
            !(breakpoint.mask.execute == mask.execute
                && (breakpoint.mask.read || breakpoint.mask.write) == (mask.read || mask.write))
        });
        self.rebuild_pages();
    }

    pub(crate) fn remove_temporary(&mut self) {
        if self
            .breakpoints
            .iter()
            .any(|breakpoint| breakpoint.temporary)
        {
            self.breakpoints.retain(|breakpoint| !breakpoint.temporary);
            self.rebuild_pages();
        }
    }

    pub fn set_enabled(&mut self, id: u32, enabled: bool) -> bool {
        let found = self
            .breakpoints
            .iter_mut()
            .find(|breakpoint| breakpoint.id == id);
        let exists = found.is_some();
        if let Some(breakpoint) = found {
            breakpoint.enabled = enabled;
        }
        self.rebuild_pages();
        exists
    }

    pub fn breakpoints(&self) -> &[Breakpoint] {
        &self.breakpoints
    }

    pub(crate) fn armed(&self, access: Access) -> bool {
        self.armed[access_index(access)]
    }

    pub(crate) fn hit(&mut self, address: u32, access: Access) -> Option<u32> {
        let address = address & ADDRESS_MASK;
        let index = access_index(access);
        let page = page_of(address);
        if self.pages[index][page / 64] & (1 << (page % 64)) == 0 {
            return None;
        }
        self.breakpoints
            .iter()
            .find(|breakpoint| {
                breakpoint.enabled
                    && breakpoint.mask.allows(access)
                    && (breakpoint.start..=breakpoint.end).contains(&address)
            })
            .map(|breakpoint| breakpoint.id)
    }

    fn breakpoint_mut(&mut self, id: u32) -> Option<&mut Breakpoint> {
        self.breakpoints
            .iter_mut()
            .find(|breakpoint| breakpoint.id == id)
    }

    pub fn set_condition(&mut self, id: u32, condition: Option<Expression>) -> bool {
        self.breakpoint_mut(id)
            .map(|breakpoint| breakpoint.condition = condition)
            .is_some()
    }

    pub fn set_log(&mut self, id: u32, log: Option<Template>) -> bool {
        self.breakpoint_mut(id)
            .map(|breakpoint| breakpoint.log = log)
            .is_some()
    }

    pub fn set_hit_target(&mut self, id: u32, target: u64) -> bool {
        self.breakpoint_mut(id)
            .map(|breakpoint| breakpoint.hit_target = target)
            .is_some()
    }

    pub(crate) fn push_log(&mut self, entry: LogEntry) {
        if self.log.len() == MAX_LOG_ENTRIES {
            self.log.pop_front();
            self.dropped_log_entries += 1;
        }
        self.log.push_back(entry);
    }

    pub fn log(&self) -> &VecDeque<LogEntry> {
        &self.log
    }

    pub fn dropped_log_entries(&self) -> u64 {
        self.dropped_log_entries
    }

    pub fn set_stop_condition(&mut self, condition: Option<Expression>) {
        self.until = condition;
    }

    pub fn take_log(&mut self) -> Vec<LogEntry> {
        self.dropped_log_entries = 0;
        self.log.drain(..).collect()
    }

    pub fn watch_port(&mut self, port: u16, watch: PortWatch) {
        self.ports.retain(|(watched, _)| *watched != port);
        if watch != PortWatch::default() {
            self.ports.push((port, watch));
        }
    }

    pub fn port_watches(&self) -> &[(u16, PortWatch)] {
        &self.ports
    }

    pub(crate) fn port(&self, port: u16) -> Option<PortWatch> {
        if self.ports.is_empty() {
            return None;
        }
        self.ports
            .iter()
            .find(|(watched, _)| *watched == port)
            .map(|(_, watch)| *watch)
    }

    pub(crate) fn stop(&mut self, reason: StopReason) {
        if self.pending.is_none() {
            self.pending = Some(reason);
        }
    }

    pub(crate) fn push_frame(&mut self, frame: Frame) {
        if self.frames.len() == MAX_CALL_DEPTH {
            self.frames.remove(0);
        }
        self.frames.push(frame);
    }

    pub(crate) fn unwind(&mut self, stack: u32, mask: u32) {
        let above = |frame: &Frame| {
            let distance = stack.wrapping_sub(frame.stack) & mask;
            distance != 0 && distance < mask / 2
        };
        while self.frames.last().is_some_and(above) {
            self.frames.pop();
        }
    }

    pub fn add_hit_counter(&mut self, address: u32) {
        let address = address & ADDRESS_MASK;
        if !self
            .hit_counters
            .iter()
            .any(|(counted, _)| *counted == address)
        {
            self.hit_counters.push((address, 0));
        }
    }

    pub fn remove_hit_counter(&mut self, address: u32) -> Option<u64> {
        let position = self
            .hit_counters
            .iter()
            .position(|(counted, _)| *counted == address & ADDRESS_MASK)?;
        Some(self.hit_counters.remove(position).1)
    }

    pub fn hit_counters(&self) -> &[(u32, u64)] {
        &self.hit_counters
    }

    pub(crate) fn count_execution(&mut self, address: u32, cycles: u64) {
        for (counted, count) in &mut self.hit_counters {
            if *counted == address {
                *count += 1;
            }
        }
        if let Some(profile) = &mut self.profile
            && let Some(bucket) = profile.get_mut((address >> PROFILE_SHIFT) as usize)
        {
            *bucket += cycles;
        }
    }

    pub(crate) fn counting(&self) -> bool {
        !self.hit_counters.is_empty() || self.profile.is_some()
    }

    pub fn profiling(&self) -> bool {
        self.profile.is_some()
    }

    pub fn set_profiling(&mut self, enabled: bool) {
        self.profile = enabled.then(|| vec![0; 1 << (24 - PROFILE_SHIFT)]);
    }

    pub fn profile(&self, top: usize) -> Vec<(u32, u64)> {
        let Some(profile) = &self.profile else {
            return Vec::new();
        };
        let mut buckets: Vec<(u32, u64)> = profile
            .iter()
            .enumerate()
            .filter(|(_, cycles)| **cycles != 0)
            .map(|(index, cycles)| ((index as u32) << PROFILE_SHIFT, *cycles))
            .collect();
        buckets.sort_by_key(|bucket| std::cmp::Reverse(bucket.1));
        buckets.truncate(top);
        buckets
    }

    pub(crate) fn record(&mut self, address: u32, cycles: u64) {
        self.history[(self.history_count % HISTORY_SIZE as u64) as usize] = (address, cycles);
        self.history_count = self.history_count.wrapping_add(1);
    }

    pub fn history(&self) -> Vec<(u32, u64)> {
        let filled = self.history_count.min(HISTORY_SIZE as u64);
        (self.history_count - filled..self.history_count)
            .map(|count| self.history[(count % HISTORY_SIZE as u64) as usize])
            .collect()
    }

    pub fn mark_cycles(&mut self, total: u64) {
        self.cycle_mark = total;
    }

    pub fn cycle_mark(&self) -> u64 {
        self.cycle_mark
    }

    pub(crate) fn console_byte(&mut self, error: bool, value: u8) {
        let buffer = if error {
            &mut self.console.errors
        } else {
            &mut self.console.output
        };
        if value != 0 && buffer.len() < MAX_CONSOLE_BYTES {
            buffer.push(value);
        }
    }

    pub fn take_console(&mut self) -> Console {
        std::mem::take(&mut self.console)
    }
}

impl Default for Debugger {
    fn default() -> Debugger {
        Debugger::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breakpoint_ranges_hit_only_inside() {
        let mut debugger = Debugger::new();
        let id = debugger.add_breakpoint(
            0xD0_0010,
            0xD0_0013,
            AccessMask {
                read: true,
                ..AccessMask::default()
            },
        );
        assert_eq!(debugger.hit(0xD0_0012, Access::Read), Some(id));
        assert_eq!(debugger.hit(0xD0_0014, Access::Read), None);
        assert_eq!(debugger.hit(0xD0_0012, Access::Write), None);
        assert!(debugger.set_enabled(id, false));
        assert_eq!(debugger.hit(0xD0_0012, Access::Read), None);
        assert!(!debugger.armed(Access::Read));
    }

    #[test]
    fn history_keeps_the_last_instructions_oldest_first() {
        let mut debugger = Debugger::new();
        assert!(debugger.history().is_empty());
        debugger.record(1, 4);
        debugger.record(2, 5);
        assert_eq!(debugger.history(), vec![(1, 4), (2, 5)]);
        for address in 0..HISTORY_SIZE as u32 + 10 {
            debugger.record(address, 1);
        }
        let history = debugger.history();
        assert_eq!(history.len(), HISTORY_SIZE);
        assert_eq!(history.first(), Some(&(10, 1)));
        assert_eq!(history.last(), Some(&(HISTORY_SIZE as u32 + 9, 1)));
    }

    #[test]
    fn unwinding_pops_frames_below_the_stack() {
        let mut debugger = Debugger::new();
        for stack in [0xD1_A800, 0xD1_A7FD] {
            debugger.push_frame(Frame {
                kind: FrameKind::Call,
                return_address: 0,
                target: 0,
                stack,
            });
        }
        debugger.unwind(0xD1_A800, ADDRESS_MASK);
        assert_eq!(debugger.frames.len(), 1);
    }
}
