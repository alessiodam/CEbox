use crate::{calc::Calc, cpu::execute::Flow};

type Handler = fn(&mut Calc) -> Flow;
type BitHandler = fn(&mut Calc, bool, u32);

const ROW_SHIFT: u8 = 4;
const COLUMN_MASK: u8 = 0xF;

fn base<const OPCODE: u8>(calc: &mut Calc) -> Flow {
    calc.execute_opcode(OPCODE)
}

fn extended<const OPCODE: u8>(calc: &mut Calc) -> Flow {
    calc.execute_extended_opcode(OPCODE)
}

fn bit<const OPCODE: u8>(calc: &mut Calc, prefixed: bool, address: u32) {
    calc.execute_bit_opcode(OPCODE, prefixed, address);
}

macro_rules! row {
    ($handler:ident, $row:literal) => {
        [
            $handler::<{ $row << ROW_SHIFT }>,
            $handler::<{ $row << ROW_SHIFT | 0x1 }>,
            $handler::<{ $row << ROW_SHIFT | 0x2 }>,
            $handler::<{ $row << ROW_SHIFT | 0x3 }>,
            $handler::<{ $row << ROW_SHIFT | 0x4 }>,
            $handler::<{ $row << ROW_SHIFT | 0x5 }>,
            $handler::<{ $row << ROW_SHIFT | 0x6 }>,
            $handler::<{ $row << ROW_SHIFT | 0x7 }>,
            $handler::<{ $row << ROW_SHIFT | 0x8 }>,
            $handler::<{ $row << ROW_SHIFT | 0x9 }>,
            $handler::<{ $row << ROW_SHIFT | 0xA }>,
            $handler::<{ $row << ROW_SHIFT | 0xB }>,
            $handler::<{ $row << ROW_SHIFT | 0xC }>,
            $handler::<{ $row << ROW_SHIFT | 0xD }>,
            $handler::<{ $row << ROW_SHIFT | 0xE }>,
            $handler::<{ $row << ROW_SHIFT | 0xF }>,
        ]
    };
}

macro_rules! table {
    ($handler:ident) => {
        [
            row!($handler, 0),
            row!($handler, 1),
            row!($handler, 2),
            row!($handler, 3),
            row!($handler, 4),
            row!($handler, 5),
            row!($handler, 6),
            row!($handler, 7),
            row!($handler, 8),
            row!($handler, 9),
            row!($handler, 10),
            row!($handler, 11),
            row!($handler, 12),
            row!($handler, 13),
            row!($handler, 14),
            row!($handler, 15),
        ]
    };
}

static BASE: [[Handler; 16]; 16] = table!(base);
static EXTENDED: [[Handler; 16]; 16] = table!(extended);
static BIT: [[BitHandler; 16]; 16] = table!(bit);

pub(super) fn execute(calc: &mut Calc, opcode: u8) -> Flow {
    BASE[usize::from(opcode >> ROW_SHIFT)][usize::from(opcode & COLUMN_MASK)](calc)
}

pub(super) fn execute_extended(calc: &mut Calc, opcode: u8) -> Flow {
    EXTENDED[usize::from(opcode >> ROW_SHIFT)][usize::from(opcode & COLUMN_MASK)](calc)
}

pub(super) fn execute_bit(calc: &mut Calc, opcode: u8, prefixed: bool, address: u32) {
    BIT[usize::from(opcode >> ROW_SHIFT)][usize::from(opcode & COLUMN_MASK)](
        calc, prefixed, address,
    );
}
