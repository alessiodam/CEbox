use crate::coprocessor::{
    Coprocessor, Fault, FaultKind,
    cpu::{CONTROL_PROCESS_STACK, EXCEPTION_HARD_FAULT, EXCEPTION_NMI, SLEEP_ON_EXIT},
    execute::Step,
};

const WORD: u32 = 4;
const FRAME_WORDS: u32 = 8;
const ENTRY_CYCLES: u64 = 15;
const RETURN_CYCLES: u64 = 13;
const ALIGNED_FLAG: u32 = 1 << 9;
const EXCEPTION_MASK: u32 = 0x3F;
const THUMB_BIT: u32 = 1 << 24;
const RETURN_HANDLER: u32 = 0xFFFF_FFF1;
const RETURN_MAIN: u32 = 0xFFFF_FFF9;
const RETURN_PROCESS: u32 = 0xFFFF_FFFD;

impl Coprocessor {
    pub(super) fn take_exception(&mut self) {
        let Some((exception, priority)) = self.cpu.best_requested() else {
            self.cpu.attention = false;
            return;
        };
        if priority >= self.cpu.execution_priority() {
            self.cpu.attention = false;
            return;
        }
        self.cpu.set_pending(exception, false);
        let address = self.cpu.pc;
        if let Err(kind) = self.enter_exception(exception) {
            self.raise_fault(Fault { address, kind });
        }
    }

    pub(super) fn raise_fault(&mut self, fault: Fault) {
        self.monitor.faults += 1;
        self.monitor.last_fault = Some(fault);
        self.debug.faulted();
        let handling = self.cpu.active & (1 << EXCEPTION_HARD_FAULT | 1 << EXCEPTION_NMI) != 0;
        if handling || self.enter_exception(EXCEPTION_HARD_FAULT).is_err() {
            self.cpu.locked_up = true;
        }
    }

    pub(super) fn enter_exception(&mut self, exception: u8) -> Step {
        let before = self.cycles;
        let sp = self.cpu.sp();
        let frame = sp.wrapping_sub(FRAME_WORDS * WORD) & !7;
        let status = self.cpu.status() | if sp & 4 != 0 { ALIGNED_FLAG } else { 0 };
        let words = [
            self.cpu.r[0],
            self.cpu.r[1],
            self.cpu.r[2],
            self.cpu.r[3],
            self.cpu.r[12],
            self.cpu.lr,
            self.cpu.pc,
            status,
        ];
        for (index, word) in words.iter().enumerate() {
            self.write(frame.wrapping_add(index as u32 * WORD), WORD, *word)?;
        }
        let link = if self.cpu.exception != 0 {
            RETURN_HANDLER
        } else if self.cpu.control & CONTROL_PROCESS_STACK != 0 {
            RETURN_PROCESS
        } else {
            RETURN_MAIN
        };
        self.cpu.set_sp(frame);
        let interrupted = self.cpu.pc;
        self.cpu.exception = exception;
        self.cpu.active |= 1 << exception;
        self.cpu.lr = link;
        self.cpu.event = true;
        self.cpu.attention = true;
        let vector = self
            .cpu
            .vector_table
            .wrapping_add(u32::from(exception) * WORD);
        let target = self.read(vector, WORD)?;
        if target & 1 == 0 {
            return Err(FaultKind::ArmState);
        }
        self.cpu.pc = target & !1;
        self.cycles = before + ENTRY_CYCLES;
        self.debug.enter(target & !1, interrupted, frame, exception);
        Ok(())
    }

    pub(super) fn return_from_exception(&mut self, link: u32) -> Step {
        let before = self.cycles;
        let process = match link {
            RETURN_HANDLER | RETURN_MAIN => false,
            RETURN_PROCESS => true,
            _ => return Err(FaultKind::BadReturn),
        };
        self.cpu.active &= !(1 << self.cpu.exception);
        let to_handler = link == RETURN_HANDLER;
        if to_handler != (self.cpu.active != 0) {
            return Err(FaultKind::BadReturn);
        }
        let frame = if process {
            self.cpu.process_stack
        } else {
            self.cpu.main_stack
        };
        let mut words = [0u32; FRAME_WORDS as usize];
        for (index, word) in words.iter_mut().enumerate() {
            *word = self.read(frame.wrapping_add(index as u32 * WORD), WORD)?;
        }
        let status = words[7];
        if status & THUMB_BIT == 0 {
            return Err(FaultKind::ArmState);
        }
        self.cpu.r[..4].copy_from_slice(&words[..4]);
        self.cpu.r[12] = words[4];
        self.cpu.lr = words[5];
        self.cpu.pc = words[6] & !1;
        self.cpu.set_flags(status);
        self.cpu.exception = if to_handler {
            (status & EXCEPTION_MASK) as u8
        } else {
            0
        };
        let restored =
            frame.wrapping_add(FRAME_WORDS * WORD) | if status & ALIGNED_FLAG != 0 { 4 } else { 0 };
        if process {
            self.cpu.process_stack = restored;
            self.cpu.control |= CONTROL_PROCESS_STACK;
        } else {
            self.cpu.main_stack = restored;
            if !to_handler {
                self.cpu.control &= !CONTROL_PROCESS_STACK;
            }
        }
        self.cpu.event = true;
        self.cpu.attention = true;
        self.cpu.sleeping = !to_handler && self.cpu.system_control & SLEEP_ON_EXIT != 0;
        self.cycles = before + RETURN_CYCLES;
        self.debug_return(self.cpu.pc);
        Ok(())
    }
}
