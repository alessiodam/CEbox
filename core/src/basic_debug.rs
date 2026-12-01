use crate::{
    calc::Calc,
    debug::{Access, AccessMask, Debugger, RunLimit, StopReason},
    os::ProgramKind,
};

const BASIC_PROGRAM_NAME: u32 = 0xD0_230E;
const BASIC_BEGIN: u32 = 0xD0_2317;
pub(crate) const BASIC_CURRENT: u32 = 0xD0_231A;
pub(crate) const BASIC_POINTER_BYTES: u32 = 3;
const BASIC_END: u32 = 0xD0_231D;
const NAME_BYTES: usize = 8;
const NEWLINE_TOKEN: u8 = 0x3F;
const MAX_PROGRAM_BYTES: u32 = 0x1_0000;
const MAX_LINE_STEPS: u32 = 100_000;
const SIZE_BYTES: u32 = 2;
const PROGRAM_TYPES: [u8; 2] = [0x05, 0x06];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BasicPosition {
    pub name: String,
    pub tokens: Vec<u8>,
    pub offset: u32,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BasicBreakpoint {
    pub program: String,
    pub line: usize,
}

impl Debugger {
    pub fn set_basic_breakpoint(&mut self, program: &str, line: usize, enabled: bool) {
        self.basic_breakpoints
            .retain(|breakpoint| !(breakpoint.program == program && breakpoint.line == line));
        if enabled {
            self.basic_breakpoints.push(BasicBreakpoint {
                program: program.to_string(),
                line,
            });
        }
        self.basic_previous_line = None;
        self.basic_cursor = None;
        self.rebuild_pages();
    }

    pub fn clear_basic_breakpoints(&mut self) {
        self.basic_breakpoints.clear();
        self.rebuild_pages();
    }

    pub fn basic_breakpoints(&self) -> &[BasicBreakpoint] {
        &self.basic_breakpoints
    }
}

impl Calc {
    fn basic_pointers(&self) -> Option<(u32, u32)> {
        if self.program_running() != Some(ProgramKind::Basic) {
            return None;
        }
        let begin = self.peek_long(BASIC_BEGIN);
        let current = self.peek_long(BASIC_CURRENT);
        let end = self.peek_long(BASIC_END);
        if end < begin || end - begin > MAX_PROGRAM_BYTES || current < begin {
            return None;
        }
        Some((begin, current.min(end + 1)))
    }

    fn basic_line(&mut self) -> Option<usize> {
        let Some((begin, current)) = self.basic_pointers() else {
            self.debug.basic_cursor = None;
            return None;
        };
        let (from, mut line) = match self.debug.basic_cursor {
            Some((cached_begin, cached_current, cached_line))
                if cached_begin == begin && cached_current <= current =>
            {
                (cached_current, cached_line)
            }
            _ => (begin, 0),
        };
        for address in from..current {
            if self.peek(address) == NEWLINE_TOKEN {
                line += 1;
            }
        }
        self.debug.basic_cursor = Some((begin, current, line));
        Some(line)
    }

    pub(crate) fn check_basic_breakpoints(&mut self) {
        let line = self.basic_line();
        let previous = std::mem::replace(&mut self.debug.basic_previous_line, line);
        let Some(line) = line else {
            return;
        };
        let candidate = previous != Some(line)
            && self
                .debug
                .basic_breakpoints
                .iter()
                .any(|breakpoint| breakpoint.line == line);
        if !candidate {
            return;
        }
        let Some((begin, _)) = self.basic_pointers() else {
            return;
        };
        let name = self.basic_program_name(begin);
        if self
            .debug
            .basic_breakpoints
            .iter()
            .any(|breakpoint| breakpoint.line == line && breakpoint.program == name)
        {
            self.debug.stop(StopReason::BasicBreakpoint { line });
        }
    }

    fn basic_program_name(&self, begin: u32) -> String {
        self.vat()
            .into_iter()
            .filter(|entry| PROGRAM_TYPES.contains(&entry.type_id))
            .find(|entry| {
                let data = self.variable_data_address(entry) + SIZE_BYTES;
                let size =
                    u32::from(self.peek(data - SIZE_BYTES)) | u32::from(self.peek(data - 1)) << 8;
                (data..=data + size).contains(&begin)
            })
            .map(|entry| entry.name.iter().map(|byte| char::from(*byte)).collect())
            .unwrap_or_else(|| {
                self.peek_range(BASIC_PROGRAM_NAME + 1, NAME_BYTES)
                    .into_iter()
                    .skip_while(|byte| *byte == 0)
                    .take_while(|byte| *byte != 0)
                    .map(char::from)
                    .collect()
            })
    }

    pub fn basic_position(&self) -> Option<BasicPosition> {
        let (begin, current) = self.basic_pointers()?;
        let end = self.peek_long(BASIC_END);
        let tokens = self.peek_range(begin, (end - begin + 1) as usize);
        let offset = current - begin;
        let line = tokens
            .iter()
            .take(offset as usize)
            .filter(|token| **token == NEWLINE_TOKEN)
            .count();
        let name = self.basic_program_name(begin);
        Some(BasicPosition {
            name,
            tokens,
            offset,
            line,
        })
    }

    pub fn step_basic_line(&mut self, limit: RunLimit) -> StopReason {
        let Some(start) = self.basic_position() else {
            return self.run(limit);
        };
        let watch = self.debug.add_breakpoint(
            BASIC_CURRENT,
            BASIC_CURRENT + 2,
            AccessMask {
                write: true,
                ..AccessMask::default()
            },
        );
        let mut reason = StopReason::Limit;
        for _ in 0..MAX_LINE_STEPS {
            reason = self.run(limit);
            let ours = matches!(reason, StopReason::Watchpoint { id, access: Access::Write, .. } if id == watch);
            if !ours {
                break;
            }
            match self.basic_position() {
                Some(position) if position.name == start.name && position.line == start.line => {
                    continue;
                }
                _ => {
                    reason = StopReason::Step;
                    break;
                }
            }
        }
        self.debug.remove_breakpoint(watch);
        reason
    }
}
