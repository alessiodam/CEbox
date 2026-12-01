pub const WORD_COUNT: usize = 0x1D0 / 4;
pub const USB_COMMAND: usize = 0x10 / 4;
pub const USB_STATUS: usize = 0x14 / 4;
pub const USB_INTERRUPT_ENABLE: usize = 0x18 / 4;
pub const FRAME_INDEX: usize = 0x1C / 4;
pub const SEGMENT: usize = 0x20 / 4;
pub const PORT_STATUS: usize = 0x30 / 4;
pub const OTG_CONTROL: usize = 0x80 / 4;
pub const OTG_INTERRUPT_STATUS: usize = 0x84 / 4;
pub const OTG_INTERRUPT_ENABLE: usize = 0x88 / 4;
pub const GLOBAL_STATUS: usize = 0xC0 / 4;
pub const GLOBAL_MASK: usize = 0xC4 / 4;
pub const DEVICE_CONTROL: usize = 0x100 / 4;
pub const PHY_TEST: usize = 0x114 / 4;
pub const SOF_FRAME: usize = 0x10C / 4;
pub const CX_FIFO: usize = 0x120 / 4;
pub const GROUP_MASK: usize = 0x130 / 4;
pub const GROUP_STATUS: usize = 0x140 / 4;
pub const GROUP0_STATUS: usize = 0x144 / 4;
pub const GROUP1_STATUS: usize = 0x148 / 4;
pub const GROUP2_STATUS: usize = 0x14C / 4;
pub const RX_ZERO_LENGTH: usize = 0x150 / 4;
pub const OUT_ENDPOINTS: usize = 0x180 / 4;
pub const ENDPOINT_MAP: usize = 0x1A0 / 4;
pub const FIFO_MAP: usize = 0x1A8 / 4;
pub const FIFO_STATUS: usize = 0x1B0 / 4;
pub const DMA_FIFO: usize = 0x1C0 / 4;
pub const DMA_CONTROL: usize = 0x1C8 / 4;
pub const DMA_ADDRESS: usize = 0x1CC / 4;
pub const GATED_START: u16 = 0x44;
pub const GATED_END: u16 = 0x1C8;
pub const EP0_DATA_START: u16 = 0x1D0;
pub const EP0_DATA_END: u16 = 0x1D4;

pub const COMMAND_RUN: u32 = 1 << 0;
pub const COMMAND_RESET: u32 = 1 << 1;
pub const COMMAND_PERIODIC: u32 = 1 << 4;
pub const COMMAND_ASYNC: u32 = 1 << 5;
pub const COMMAND_DEFAULT: u32 = 0x0008_0B00;
pub const STATUS_PORT_CHANGE: u32 = 1 << 2;
pub const STATUS_HALTED: u32 = 1 << 12;
pub const STATUS_PERIODIC: u32 = 1 << 14;
pub const STATUS_ASYNC: u32 = 1 << 15;
pub const PORT_ENABLED: u32 = 1 << 2;
pub const PORT_ENABLE_CHANGE: u32 = 1 << 3;
pub const PORT_RESET: u32 = 1 << 8;
pub const PORT_CLEAR_MASK: u32 = 0x2E;
pub const PORT_RESET_FIELD: u32 = 0x7F_0100;
pub const PORT_WRITE_MASK: u32 = 0x7F_0180;
pub const OTG_B_SESSION_END: u32 = 1 << 16;
pub const OTG_SESSION_VALID: u32 = 1 << 19 | 1 << 18 | 1 << 17;
pub const OTG_A_VBUS_VALID: u32 = 1 << 19;
pub const OTG_ROLE_DEVICE: u32 = 1 << 20;
pub const OTG_B_DEVICE: u32 = 1 << 21;
pub const OTG_SPEED_MASK: u32 = 3 << 22;
pub const OTG_SPEED_HIGH: u32 = 2 << 22;
pub const OTG_B_SESSION_END_INTERRUPT: u32 = 1 << 6;
pub const DEVICE_FULL_SPEED_FORCED: u32 = 1 << 9;
pub const DEVICE_GLOBAL_INTERRUPT: u32 = 1 << 2;
pub const PHY_UNPLUG: u32 = 1 << 0;
pub const DMA_GATE_SHIFT: u32 = 31;
pub const GLOBAL_DEVICE: u32 = 1 << 0;
pub const GLOBAL_OTG: u32 = 1 << 1;
pub const GLOBAL_HOST: u32 = 1 << 2;
pub const GROUP_MASKS: [u32; 3] = [0x3F, 0xF_00FF, 0x7FF];
pub const CX_FINISHED: u32 = 1 << 0;
pub const CX_SETUP_CLEAR: u32 = 0x0F;
pub const CX_FIFO_FULL: u32 = 1 << 4;
pub const CX_FIFO_EMPTY: u32 = 1 << 5;
pub const CX_FIFO_EMPTY_SHIFT: u32 = 8;
pub const CX_BYTE_COUNT_MASK: u32 = 0x00FF_FFFF;
pub const GROUP0_SETUP: u32 = 1 << 0;
pub const GROUP0_END: u32 = 1 << 3;
pub const GROUP1_IN_SHIFT: u32 = 16;
pub const GROUP1_RX_BITS: u32 = 3;
pub const GROUP1_OUT_BIT: u32 = 1;
pub const GROUP2_RESET: u32 = 1 << 0;
pub const GROUP2_RESUME: u32 = 1 << 2;
pub const GROUP2_ZERO_LENGTH_RX: u32 = 1 << 6;
pub const GROUP2_DMA_FINISHED: u32 = 1 << 7;
pub const GROUP2_DMA_ERROR: u32 = 1 << 8;
pub const MAX_PACKET_MASK: u32 = 0x7FF;
pub const FIFO_RESET: u32 = 1 << 12;
pub const FIFO_INDEX_MASK: u8 = 3;
pub const ENDPOINT_COUNT: u8 = 8;
pub const ENDPOINT_OUT_SHIFT: u8 = 4;
pub const DMA_FIFO_CX: u32 = 1 << 4;
pub const DMA_START: u32 = 1 << 0;
pub const DMA_MEMORY_TO_FIFO: u32 = 1 << 1;
pub const DMA_LENGTH_SHIFT: u32 = 8;
pub const DMA_LENGTH_MASK: u32 = 0x1_FFFF;
pub const DMA_BUFFER_SIZE: usize = 0x5000;
pub const SOF_FRAME_MASK: u32 = 0x7FF;
pub const FIFO_MAP_MASK: u32 = 0x3F;
pub const BYTE_MASK: u32 = 0xFF;

pub const DEFAULTS: [(usize, u32); 15] = [
    (0x00, 0x0100_0010),
    (0x04, 0x0000_0001),
    (0x08, 0x0000_0006),
    (0x10, COMMAND_DEFAULT),
    (0x14, STATUS_HALTED),
    (0x40, 0x0000_0181),
    (0x80, 0x0031_0E20),
    (0x100, 0x0000_0020),
    (0x120, 0x0000_0F20),
    (0x140, 0x0000_0006),
    (0x148, 0x0005_0000),
    (0x14C, 0x0000_0200),
    (0x1A0, 0xFFFF_FFFF),
    (0x1A4, 0xFFFF_FFFF),
    (0x1A8, 0x0F0F_0F0F),
];
pub const ENDPOINT_DEFAULT: u32 = 0x0000_0200;
pub const ENDPOINT_START: usize = 0x160 / 4;
pub const ENDPOINT_REGISTER_COUNT: usize = 16;

#[derive(Clone, Copy)]
pub enum Kind {
    ReadOnly,
    Masked(u32),
    ClearOnWrite(u32),
}

pub fn kind(offset: usize) -> Kind {
    match offset {
        0x10 => Kind::Masked(0xFF_0BFF),
        0x14 => Kind::ClearOnWrite(0x3F),
        0x18 => Kind::Masked(0x3F),
        0x1C => Kind::Masked(0x3FFF),
        0x24 => Kind::Masked(!0xFFF),
        0x28 => Kind::Masked(!0x1F),
        0x40 => Kind::Masked(0xFFF),
        0x44 => Kind::Masked(0x7FFF),
        0x48 => Kind::Masked(0xFFF),
        0x80 => Kind::Masked(0x1A00_FFF7),
        0x84 => Kind::ClearOnWrite(0x1F71),
        0x88 => Kind::Masked(0x1F71),
        0xC0 => Kind::ClearOnWrite(0x07),
        0xC4 => Kind::Masked(0x0F),
        0x100 => Kind::Masked(0x2AF),
        0x104 => Kind::Masked(0xFF),
        0x108 => Kind::Masked(0x7A),
        0x110 => Kind::Masked(0xFFFF),
        0x114 => Kind::Masked(0x1F),
        0x118 => Kind::Masked(0x3F),
        0x124 => Kind::Masked(0x7),
        0x130 => Kind::Masked(0x07),
        0x134 => Kind::Masked(GROUP_MASKS[0]),
        0x138 => Kind::Masked(GROUP_MASKS[1]),
        0x13C => Kind::Masked(GROUP_MASKS[2]),
        0x140 => Kind::ClearOnWrite(0x07),
        0x144 => Kind::ClearOnWrite(GROUP_MASKS[0]),
        0x148 => Kind::ClearOnWrite(GROUP_MASKS[1]),
        0x14C => Kind::ClearOnWrite(GROUP_MASKS[2]),
        0x150 | 0x154 => Kind::Masked(0xFF),
        0x158 => Kind::Masked(0xFF_00FF),
        0x160..=0x17C => Kind::Masked(0xFFFF),
        0x180..=0x19C => Kind::Masked(0x1FFF),
        0x1AC => Kind::Masked(0x3F3F_3F3F),
        0x1C0 => Kind::Masked(0x1F),
        0x1C8 => Kind::Masked(0x81FF_FF16),
        0x1CC => Kind::Masked(!0),
        _ => Kind::ReadOnly,
    }
}

pub const FRAME_LIST_BASE: usize = 0x24 / 4;
pub const ASYNC_LIST_ADDRESS: usize = 0x28 / 4;
pub const COMMAND_FRAME_LIST_SHIFT: u32 = 2;
pub const COMMAND_FRAME_LIST_MASK: u32 = 3;
pub const COMMAND_DOORBELL: u32 = 1 << 6;
pub const STATUS_INTERRUPT: u32 = 1 << 0;
pub const STATUS_ERROR: u32 = 1 << 1;
pub const STATUS_FRAME_ROLLOVER: u32 = 1 << 3;
pub const STATUS_DOORBELL: u32 = 1 << 5;
pub const FRAME_INDEX_MASK: u32 = 0x3FFF;
pub const MICROFRAMES_PER_FRAME: u32 = 8;
pub const MICROFRAME_SHIFT: u32 = 3;
pub const MAX_FRAME_LIST_ENTRIES: u32 = 1024;
pub const PORT_CONNECTED: u32 = 1 << 0;
pub const PORT_CONNECT_CHANGE: u32 = 1 << 1;
pub const PORT_LINE_MASK: u32 = 3 << 10;
pub const PORT_LINE_J: u32 = 2 << 10;
pub const PORT_LINE_K: u32 = 1 << 10;
pub const OTG_A_BUS_REQUEST: u32 = 1 << 4;
pub const OTG_A_BUS_DROP: u32 = 1 << 5;
pub const OTG_SPEED_LOW: u32 = 1 << 22;
pub const OTG_ROLE_CHANGE_INTERRUPT: u32 = 1 << 8;
pub const OTG_ID_CHANGE_INTERRUPT: u32 = 1 << 9;
pub const OTG_A_PLUG_REMOVED_INTERRUPT: u32 = 1 << 12;
pub const TX_ZERO_LENGTH: usize = 0x154 / 4;
pub const FIFO_CONFIG: usize = 0x1AC / 4;
pub const FIFO_CONFIG_ENABLE: u32 = 1 << 5;
pub const FIFO_MAP_DIRECTION_SHIFT: u32 = 4;
pub const FIFO_MAP_DIRECTION_MASK: u32 = 3;
pub const FIFO_DIRECTION_OUT: u32 = 0;
pub const FIFO_DIRECTION_IN: u32 = 1;
pub const FIFO_DIRECTION_BOTH: u32 = 2;
pub const FIFO_COUNT_MASK: u32 = 0x7FF;
pub const ENDPOINT_STALL: u32 = 1 << 11;
pub const ENDPOINT_ZERO_LENGTH_TX: u32 = 1 << 15;
pub const CX_STALL: u32 = 1 << 2;
pub const CX_BYTE_COUNT_SHIFT: u32 = 24;
pub const CX_BYTE_COUNT_FIELD: u32 = 0x7F;
pub const CX_PACKET_SIZE: usize = 64;
pub const GROUP0_CX_IN: u32 = 1 << 1;
pub const GROUP0_CX_OUT: u32 = 1 << 2;
pub const GROUP2_ZERO_LENGTH_TX: u32 = 1 << 5;
pub const FIFO_COUNT: usize = 4;
pub const ALL_FIFOS: u8 = 0x0F;
