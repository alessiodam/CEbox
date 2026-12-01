use crate::debugger::snapshot::Snapshot;

#[derive(Default)]
pub struct Changes {
    stop_cycles: u64,
    stop_instructions: u64,
    registers: Vec<u32>,
    previous_registers: Vec<u32>,
    memory_address: u32,
    memory: Vec<u8>,
    previous_memory: Vec<u8>,
    previous_cycles: Option<u64>,
    previous_instructions: u64,
}

impl Changes {
    pub fn observe(&mut self, snapshot: &Snapshot, memory_address: u32) {
        if snapshot.running {
            return;
        }
        let memory = &snapshot.dock.memory;
        if snapshot.cycles == self.stop_cycles && !self.registers.is_empty() {
            if self.memory_address != memory_address {
                self.memory_address = memory_address;
                self.memory = memory.clone();
                self.previous_memory.clear();
            }
            return;
        }
        let registers: Vec<u32> = snapshot
            .registers
            .iter()
            .map(|register| register.value)
            .collect();
        self.previous_registers = std::mem::replace(&mut self.registers, registers);
        self.previous_memory = if self.memory_address == memory_address {
            std::mem::replace(&mut self.memory, memory.clone())
        } else {
            self.memory = memory.clone();
            Vec::new()
        };
        self.memory_address = memory_address;
        if !self.previous_registers.is_empty() {
            self.previous_cycles = Some(self.stop_cycles);
            self.previous_instructions = self.stop_instructions;
        }
        self.stop_cycles = snapshot.cycles;
        self.stop_instructions = snapshot.instructions;
    }

    pub fn register_changed(&self, index: usize) -> bool {
        !self.previous_registers.is_empty()
            && self.previous_registers.get(index) != self.registers.get(index)
    }

    pub fn byte_changed(&self, offset: usize) -> bool {
        !self.previous_memory.is_empty()
            && self.previous_memory.get(offset) != self.memory.get(offset)
    }

    pub fn since_last_stop(&self) -> Option<(u64, u64)> {
        self.previous_cycles.map(|cycles| {
            (
                self.stop_cycles.saturating_sub(cycles),
                self.stop_instructions
                    .saturating_sub(self.previous_instructions),
            )
        })
    }
}
