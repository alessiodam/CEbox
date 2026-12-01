use crate::usb::{
    controller::Controller,
    peripheral::{Outcome, Packet, Peripheral, Pid},
    registers::*,
};

pub(super) const ADDRESS_MASK: u32 = 0x7_FFFF;
pub(super) const LINK_ADDRESS_MASK: u32 = 0x7_FFE0;
pub(super) const LINK_TERMINATE: u32 = 1;
pub(super) const LINK_TYPE_SHIFT: u32 = 1;
pub(super) const LINK_TYPE_MASK: u32 = 3;
pub(super) const LINK_TYPE_QH: u32 = 1;
pub(super) const QH_CHARACTERISTICS: u32 = 4;
pub(super) const QH_CAPABILITIES: u32 = 8;
pub(super) const QH_CURRENT: u32 = 12;
pub(super) const QH_OVERLAY: u32 = 16;
pub(super) const QTD_SIZE: u32 = 32;
pub(super) const QTD_NEXT: u32 = 0;
pub(super) const QTD_ALTERNATE: u32 = 4;
pub(super) const QTD_TOKEN: u32 = 8;
pub(super) const QTD_BUFFER: u32 = 12;
pub(super) const QTD_BUFFER_1: u32 = 16;
pub(super) const QTD_BUFFER_2: u32 = 20;
pub(super) const DEVICE_ADDRESS_MASK: u32 = 0x7F;
pub(super) const ENDPOINT_SHIFT: u32 = 8;
pub(super) const ENDPOINT_MASK: u32 = 0xF;
pub(super) const TOGGLE_CONTROL: u32 = 1 << 14;
pub(super) const MAX_PACKET_SHIFT: u32 = 16;
pub(super) const MAX_PACKET_FIELD: u32 = 0x7FF;
pub(super) const START_MASK_FIRST: u32 = 1;
pub(super) const TOKEN_ACTIVE: u32 = 1 << 7;
pub(super) const TOKEN_HALTED: u32 = 1 << 6;
pub(super) const TOKEN_BABBLE: u32 = 1 << 4;
pub(super) const TOKEN_TRANSACTION_ERROR: u32 = 1 << 3;
pub(super) const TOKEN_PID_SHIFT: u32 = 8;
pub(super) const TOKEN_PID_MASK: u32 = 3;
pub(super) const TOKEN_ERROR_COUNT: u32 = 3 << 10;
pub(super) const TOKEN_PAGE_SHIFT: u32 = 12;
pub(super) const TOKEN_PAGE_MASK: u32 = 7 << 12;
pub(super) const TOKEN_INTERRUPT: u32 = 1 << 15;
pub(super) const TOKEN_TOTAL_SHIFT: u32 = 16;
pub(super) const TOKEN_TOTAL_MASK: u32 = 0x7FFF;
pub(super) const TOKEN_TOGGLE: u32 = 1 << 31;
pub(super) const PID_OUT: u32 = 0;
pub(super) const PID_IN: u32 = 1;
pub(super) const PID_SETUP: u32 = 2;
pub(super) const PAGE_SIZE: usize = 0x1000;
pub(super) const PAGE_OFFSET_MASK: u32 = 0xFFF;
pub(super) const PAGE_ADDRESS_MASK: u32 = 0x7_F000;
pub(super) const BUFFER_PAGES: usize = 5;
pub(super) const PROGRESS_MASK_1: u32 = 0xFF;
pub(super) const PROGRESS_MASK_2: u32 = 0xFFF;

pub(super) fn read(ram: &[u8], address: u32) -> u32 {
    let start = (address & ADDRESS_MASK) as usize;
    let mut bytes = [0; 4];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = ram.get(start + index).copied().unwrap_or(0);
    }
    u32::from_le_bytes(bytes)
}

pub(super) fn write(ram: &mut [u8], address: u32, value: u32) {
    let start = (address & ADDRESS_MASK) as usize;
    for (index, byte) in value.to_le_bytes().into_iter().enumerate() {
        if let Some(target) = ram.get_mut(start + index) {
            *target = byte;
        }
    }
}

pub(super) fn is_queue_head(link: u32) -> bool {
    link & LINK_TERMINATE == 0 && (link >> LINK_TYPE_SHIFT) & LINK_TYPE_MASK == LINK_TYPE_QH
}

pub(super) fn pieces(
    ram: &[u8],
    overlay: u32,
    start: usize,
    length: usize,
) -> Vec<(usize, usize, usize)> {
    let mut pieces = Vec::with_capacity(BUFFER_PAGES + 1);
    let mut done = 0;
    while done < length {
        let position = start + done;
        let page = (position / PAGE_SIZE) as u32;
        let within = position % PAGE_SIZE;
        let count = (PAGE_SIZE - within).min(length - done);
        let pointer = read(ram, overlay + QTD_BUFFER + page * 4);
        let address = ((pointer & PAGE_ADDRESS_MASK) as usize + within) & ADDRESS_MASK as usize;
        pieces.push((done, address, count));
        done += count;
    }
    pieces
}

pub(super) fn copy_from_ram(ram: &[u8], overlay: u32, start: usize, data: &mut [u8]) {
    for (done, address, count) in pieces(ram, overlay, start, data.len()) {
        let target = &mut data[done..done + count];
        match ram.get(address..address + count) {
            Some(source) => target.copy_from_slice(source),
            None => target.fill(0),
        }
    }
}

pub(super) fn copy_to_ram(ram: &mut [u8], overlay: u32, start: usize, data: &[u8]) {
    for (done, address, count) in pieces(ram, overlay, start, data.len()) {
        if let Some(target) = ram.get_mut(address..address + count) {
            target.copy_from_slice(&data[done..done + count]);
        }
    }
}

pub(super) fn advance(ram: &mut [u8], queue_head: u32, characteristics: u32) {
    let overlay = queue_head + QH_OVERLAY;
    let token = read(ram, overlay + QTD_TOKEN);
    if token & (TOKEN_ACTIVE | TOKEN_HALTED) != 0 {
        return;
    }
    let total = (token >> TOKEN_TOTAL_SHIFT) & TOKEN_TOTAL_MASK;
    let alternate = read(ram, overlay + QTD_ALTERNATE);
    let link = if total != 0 && alternate & LINK_TERMINATE == 0 {
        alternate
    } else {
        read(ram, overlay + QTD_NEXT)
    };
    if link & LINK_TERMINATE != 0 {
        return;
    }
    let descriptor = link & LINK_ADDRESS_MASK;
    if read(ram, descriptor + QTD_TOKEN) & TOKEN_ACTIVE == 0 {
        return;
    }
    for offset in (0..QTD_SIZE).step_by(4) {
        let value = read(ram, descriptor + offset);
        write(ram, overlay + offset, value);
    }
    write(ram, queue_head + QH_CURRENT, descriptor);
    if characteristics & TOGGLE_CONTROL == 0 {
        let loaded = read(ram, overlay + QTD_TOKEN);
        write(
            ram,
            overlay + QTD_TOKEN,
            (loaded & !TOKEN_TOGGLE) | (token & TOKEN_TOGGLE),
        );
    }
    let progress = read(ram, overlay + QTD_BUFFER_1);
    write(ram, overlay + QTD_BUFFER_1, progress & !PROGRESS_MASK_1);
    let tag = read(ram, overlay + QTD_BUFFER_2);
    write(ram, overlay + QTD_BUFFER_2, tag & !PROGRESS_MASK_2);
}

pub(super) struct Result {
    pub(super) token: u32,
    pub(super) status: u32,
}

pub(super) fn halt(token: u32, error: u32) -> u32 {
    (token & !TOKEN_ACTIVE) | TOKEN_HALTED | error
}

pub(super) fn execute(
    ram: &mut [u8],
    queue_head: u32,
    periodic: bool,
    device: &mut dyn Peripheral,
    scratch: &mut [u8],
) -> Option<Result> {
    let characteristics = read(ram, queue_head + QH_CHARACTERISTICS);
    let overlay = queue_head + QH_OVERLAY;
    let token = read(ram, overlay + QTD_TOKEN);
    if token & TOKEN_ACTIVE == 0 || token & TOKEN_HALTED != 0 {
        return None;
    }
    let interrupt = if token & TOKEN_INTERRUPT != 0 {
        STATUS_INTERRUPT
    } else {
        0
    };
    let failed = |error: u32| Result {
        token: halt(token, error),
        status: STATUS_ERROR | interrupt,
    };
    let transaction_error = || Result {
        token: halt(token & !TOKEN_ERROR_COUNT, TOKEN_TRANSACTION_ERROR),
        status: STATUS_ERROR | interrupt,
    };
    let total = ((token >> TOKEN_TOTAL_SHIFT) & TOKEN_TOTAL_MASK) as usize;
    let page = ((token & TOKEN_PAGE_MASK) >> TOKEN_PAGE_SHIFT) as usize;
    let offset = (read(ram, overlay + QTD_BUFFER) & PAGE_OFFSET_MASK) as usize;
    let start = page * PAGE_SIZE + offset;
    let pid = match (token >> TOKEN_PID_SHIFT) & TOKEN_PID_MASK {
        PID_OUT => Pid::Out,
        PID_IN => Pid::In,
        PID_SETUP => Pid::Setup,
        _ => return Some(transaction_error()),
    };
    if total > scratch.len() || start + total > BUFFER_PAGES * PAGE_SIZE {
        return Some(transaction_error());
    }
    let max_packet = ((characteristics >> MAX_PACKET_SHIFT) & MAX_PACKET_FIELD) as usize;
    let packet = Packet {
        address: (characteristics & DEVICE_ADDRESS_MASK) as u8,
        endpoint: ((characteristics >> ENDPOINT_SHIFT) & ENDPOINT_MASK) as u8,
        pid,
        periodic,
        max_packet,
    };
    let data = &mut scratch[..total];
    if pid == Pid::In {
        data.fill(0);
    } else {
        copy_from_ram(ram, overlay, start, data);
    }
    let received = match device.transfer(&packet, data) {
        Outcome::Nak => return None,
        Outcome::Stall => return Some(failed(0)),
        Outcome::NoResponse => return Some(transaction_error()),
        Outcome::Babble => return Some(failed(TOKEN_BABBLE)),
        Outcome::Ack(count) if pid == Pid::In && count > total => {
            return Some(failed(TOKEN_BABBLE));
        }
        Outcome::Ack(count) => count,
    };
    let moved = if pid == Pid::In {
        copy_to_ram(ram, overlay, start, &data[..received]);
        received
    } else {
        total
    };
    let short = pid == Pid::In && received < total;
    let packet_size = max_packet.max(1);
    let mut packets = moved.div_ceil(packet_size).max(1);
    if short && received > 0 && received.is_multiple_of(packet_size) {
        packets += 1;
    }
    let position = start + moved;
    let mut updated = token & !(TOKEN_ACTIVE | TOKEN_PAGE_MASK);
    updated &= !(TOKEN_TOTAL_MASK << TOKEN_TOTAL_SHIFT);
    updated |= ((total - moved) as u32) << TOKEN_TOTAL_SHIFT;
    updated |= (((position / PAGE_SIZE).min(BUFFER_PAGES - 1)) as u32) << TOKEN_PAGE_SHIFT;
    if packets % 2 == 1 {
        updated ^= TOKEN_TOGGLE;
    }
    let buffer = read(ram, overlay + QTD_BUFFER);
    write(
        ram,
        overlay + QTD_BUFFER,
        (buffer & !PAGE_OFFSET_MASK) | (position % PAGE_SIZE) as u32,
    );
    Some(Result {
        token: updated,
        status: if short { STATUS_INTERRUPT } else { interrupt },
    })
}

pub(super) fn write_back(
    controller: &mut Controller,
    ram: &mut [u8],
    queue_head: u32,
    result: &Result,
) {
    let overlay = queue_head + QH_OVERLAY;
    write(ram, overlay + QTD_TOKEN, result.token);
    let current = read(ram, queue_head + QH_CURRENT) & LINK_ADDRESS_MASK;
    write(ram, current + QTD_TOKEN, result.token);
    let offset = read(ram, overlay + QTD_BUFFER) & PAGE_OFFSET_MASK;
    let pointer = read(ram, current + QTD_BUFFER);
    write(
        ram,
        current + QTD_BUFFER,
        (pointer & !PAGE_OFFSET_MASK) | offset,
    );
    controller.words[USB_STATUS] |= result.status;
}
