use std::collections::VecDeque;

use crate::{
    coprocessor::{Coprocessor, ResetCause},
    debug::{Access, AccessMask, Expression, Template},
};

const HISTORY_SIZE: usize = 256;
const MAX_FRAMES: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArmBreakpoint {
    pub id: u32,
    pub start: u32,
    pub end: u32,
    pub mask: AccessMask,
    pub enabled: bool,
    pub hits: u64,
    pub hit_target: u64,
    pub temporary: bool,
    pub condition: Option<Expression>,
    pub log: Option<Template>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArmStop {
    Breakpoint {
        id: u32,
        address: u32,
    },
    Watchpoint {
        id: u32,
        address: u32,
        access: Access,
        value: u32,
    },
    Step,
    Fault,
    Reset(ResetCause),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArmFrame {
    pub target: u32,
    pub return_address: u32,
    pub stack: u32,
    pub exception: u8,
}

#[derive(Clone, Debug)]
pub struct ArmDebugger {
    breakpoints: Vec<ArmBreakpoint>,
    next_id: u32,
    pub frames: Vec<ArmFrame>,
    history: [(u32, u64); HISTORY_SIZE],
    history_count: u64,
    pub stop_on_fault: bool,
    pub stop_on_reset: bool,
    pub(super) watches_data: bool,
    watches_code: bool,
    resume: Option<u32>,
    pub(crate) steps_left: Option<u64>,
    pending: VecDeque<ArmStop>,
    pub(crate) undelivered: Option<ArmStop>,
}

impl Default for ArmDebugger {
    fn default() -> ArmDebugger {
        ArmDebugger {
            breakpoints: Vec::new(),
            next_id: 1,
            frames: Vec::new(),
            history: [(0, 0); HISTORY_SIZE],
            history_count: 0,
            stop_on_fault: false,
            stop_on_reset: false,
            watches_data: false,
            watches_code: false,
            resume: None,
            steps_left: None,
            pending: VecDeque::new(),
            undelivered: None,
        }
    }
}

impl ArmDebugger {
    pub(super) fn reset(&mut self) {
        self.frames.clear();
        self.pending.clear();
        self.resume = None;
    }

    fn update(&mut self) {
        let enabled = || self.breakpoints.iter().filter(|point| point.enabled);
        let watches_code = enabled().any(|point| point.mask.execute);
        let watches_data = enabled().any(|point| point.mask.read || point.mask.write);
        self.watches_code = watches_code;
        self.watches_data = watches_data;
    }

    pub fn breakpoints(&self) -> &[ArmBreakpoint] {
        &self.breakpoints
    }

    pub fn breakpoint_mut(&mut self, id: u32) -> Option<&mut ArmBreakpoint> {
        self.breakpoints.iter_mut().find(|point| point.id == id)
    }

    pub fn add_breakpoint(&mut self, start: u32, end: u32, mask: AccessMask) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.breakpoints.push(ArmBreakpoint {
            id,
            start,
            end: end.max(start),
            mask,
            enabled: true,
            hits: 0,
            hit_target: 0,
            temporary: false,
            condition: None,
            log: None,
        });
        self.update();
        id
    }

    pub(crate) fn add_temporary(&mut self, address: u32) {
        let id = self.add_breakpoint(address, address, AccessMask::EXECUTE);
        if let Some(point) = self.breakpoint_mut(id) {
            point.temporary = true;
        }
    }

    pub(crate) fn remove_temporary(&mut self) {
        self.breakpoints.retain(|point| !point.temporary);
        self.update();
    }

    pub fn remove_breakpoint(&mut self, id: u32) -> bool {
        let before = self.breakpoints.len();
        self.breakpoints.retain(|point| point.id != id);
        self.update();
        before != self.breakpoints.len()
    }

    pub fn set_enabled(&mut self, id: u32, enabled: bool) -> bool {
        let found = self
            .breakpoint_mut(id)
            .map(|point| point.enabled = enabled)
            .is_some();
        self.update();
        found
    }

    pub(crate) fn watching(&self) -> bool {
        self.watches_code || self.watches_data || self.stop_on_fault || self.steps_left.is_some()
    }

    pub(crate) fn armed(&self) -> bool {
        self.watching() || self.stop_on_reset
    }

    pub(crate) fn drop_pending(&mut self) {
        self.pending.clear();
    }

    pub(crate) fn resume_from(&mut self, address: u32) {
        self.resume = Some(address);
    }

    pub(super) fn before(&mut self, pc: u32) -> Option<ArmStop> {
        if let Some(stop) = self.pending.pop_front() {
            return Some(stop);
        }
        if self.steps_left == Some(0) {
            self.steps_left = None;
            return Some(ArmStop::Step);
        }
        if self.resume.take() == Some(pc) || !self.watches_code {
            return None;
        }
        let hits = self.breakpoints.iter().filter(|point| {
            point.enabled && point.mask.execute && (point.start..=point.end).contains(&pc)
        });
        self.pending.extend(hits.map(|point| ArmStop::Breakpoint {
            id: point.id,
            address: pc,
        }));
        self.pending.pop_front()
    }

    pub(super) fn after(&mut self) -> Option<ArmStop> {
        if let Some(left) = &mut self.steps_left {
            *left = left.saturating_sub(1);
        }
        let stop = self.pending.pop_front();
        if stop.is_none() && self.steps_left == Some(0) {
            self.steps_left = None;
            return Some(ArmStop::Step);
        }
        stop
    }

    #[inline(never)]
    pub(super) fn data(&mut self, address: u32, size: u32, value: u32, write: bool) {
        let last = address.wrapping_add(size - 1);
        let hits = self.breakpoints.iter().filter(|point| {
            let wanted = if write {
                point.mask.write
            } else {
                point.mask.read
            };
            point.enabled && wanted && point.start <= last && address <= point.end
        });
        self.pending.extend(hits.map(|point| ArmStop::Watchpoint {
            id: point.id,
            address,
            access: if write { Access::Write } else { Access::Read },
            value,
        }));
    }

    pub(super) fn faulted(&mut self) {
        if self.stop_on_fault {
            self.pending.push_back(ArmStop::Fault);
        }
    }

    pub(super) fn enter(&mut self, target: u32, from: u32, stack: u32, exception: u8) {
        if self.frames.len() == MAX_FRAMES {
            self.frames.remove(0);
        }
        self.frames.push(ArmFrame {
            target,
            return_address: from,
            stack,
            exception,
        });
    }

    #[inline(always)]
    pub(super) fn record(&mut self, address: u32, cycles: u64) {
        self.history[self.history_count as usize % HISTORY_SIZE] = (address, cycles);
        self.history_count = self.history_count.wrapping_add(1);
    }

    pub fn history(&self) -> Vec<(u32, u64)> {
        let filled = self.history_count.min(HISTORY_SIZE as u64);
        (self.history_count - filled..self.history_count)
            .map(|count| self.history[count as usize % HISTORY_SIZE])
            .collect()
    }
}

impl Coprocessor {
    #[inline(always)]
    pub(super) fn debug_call(&mut self, target: u32, from: u32) {
        let stack = self.cpu.sp();
        self.debug.enter(target, from, stack, 0);
    }

    #[inline(always)]
    pub(super) fn debug_return(&mut self, target: u32) {
        let recent = self
            .debug
            .frames
            .iter()
            .rposition(|frame| frame.return_address & !1 == target);
        if let Some(position) = recent {
            self.debug.frames.truncate(position);
        }
    }
}
