use crate::usb::{
    controller::Controller,
    peripheral::Peripheral,
    qtd::{
        LINK_ADDRESS_MASK, QH_CAPABILITIES, QH_CHARACTERISTICS, START_MASK_FIRST, TOKEN_HALTED,
        advance, execute, is_queue_head, read, write_back,
    },
    registers::*,
};

const FRAME_LIST_MASK: u32 = 0x7_F000;
const WALK_LIMIT: usize = 1024;
const TRANSACTIONS_PER_FRAME: usize = 64;

fn process(
    controller: &mut Controller,
    ram: &mut [u8],
    queue_head: u32,
    periodic: bool,
    device: &mut dyn Peripheral,
    scratch: &mut [u8],
) {
    let transactions = if periodic { 1 } else { TRANSACTIONS_PER_FRAME };
    for _ in 0..transactions {
        let characteristics = read(ram, queue_head + QH_CHARACTERISTICS);
        advance(ram, queue_head, characteristics);
        let Some(result) = execute(ram, queue_head, periodic, device, scratch) else {
            return;
        };
        write_back(controller, ram, queue_head, &result);
        if result.token & TOKEN_HALTED != 0 {
            return;
        }
    }
}

fn walk_periodic(
    controller: &mut Controller,
    ram: &mut [u8],
    device: &mut dyn Peripheral,
    scratch: &mut [u8],
    index: u32,
) {
    let base = controller.words[FRAME_LIST_BASE] & FRAME_LIST_MASK;
    let mut link = read(ram, base | (index * 4));
    for _ in 0..WALK_LIMIT {
        if !is_queue_head(link) {
            return;
        }
        let queue_head = link & LINK_ADDRESS_MASK;
        if read(ram, queue_head + QH_CAPABILITIES) & START_MASK_FIRST != 0 {
            process(controller, ram, queue_head, true, device, scratch);
        }
        link = read(ram, queue_head);
    }
}

fn walk_async(
    controller: &mut Controller,
    ram: &mut [u8],
    device: &mut dyn Peripheral,
    scratch: &mut [u8],
) {
    let start = controller.words[ASYNC_LIST_ADDRESS] & LINK_ADDRESS_MASK;
    let mut queue_head = start;
    for _ in 0..WALK_LIMIT {
        process(controller, ram, queue_head, false, device, scratch);
        let link = read(ram, queue_head);
        if !is_queue_head(link) {
            return;
        }
        queue_head = link & LINK_ADDRESS_MASK;
        if queue_head == start {
            return;
        }
    }
}

pub fn frame(
    controller: &mut Controller,
    ram: &mut [u8],
    device: &mut dyn Peripheral,
    scratch: &mut [u8],
) {
    if !controller.host_running() {
        return;
    }
    let index = (controller.words[FRAME_INDEX] + MICROFRAMES_PER_FRAME) & FRAME_INDEX_MASK;
    controller.words[FRAME_INDEX] = index;
    let size_code =
        (controller.words[USB_COMMAND] >> COMMAND_FRAME_LIST_SHIFT) & COMMAND_FRAME_LIST_MASK;
    let entries = MAX_FRAME_LIST_ENTRIES >> size_code;
    let entry = (index >> MICROFRAME_SHIFT) & (entries - 1);
    if entry == 0 {
        controller.words[USB_STATUS] |= STATUS_FRAME_ROLLOVER;
    }
    if controller.words[PORT_STATUS] & PORT_ENABLED != 0 {
        if controller.words[USB_STATUS] & STATUS_PERIODIC != 0 {
            walk_periodic(controller, ram, device, scratch, entry);
        }
        if controller.words[USB_STATUS] & STATUS_ASYNC != 0 {
            walk_async(controller, ram, device, scratch);
        }
    }
    if controller.words[USB_COMMAND] & COMMAND_DOORBELL != 0 {
        controller.words[USB_COMMAND] &= !COMMAND_DOORBELL;
        controller.words[USB_STATUS] |= STATUS_DOORBELL;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::qtd::*;
    use crate::{
        schedule::Schedule,
        usb::{ethernet::Ethernet, peripheral::Speed},
    };

    const RAM: usize = 0x8_0000;
    const QUEUE_HEAD: u32 = 0x1000;
    const SETUP_QTD: u32 = 0x1100;
    const DATA_QTD: u32 = 0x1120;
    const STATUS_QTD: u32 = 0x1140;
    const SETUP_BUFFER: u32 = 0x2000;
    const DATA_BUFFER: u32 = 0x2FF8;
    const PID_SETUP_TOKEN: u32 = 2 << TOKEN_PID_SHIFT;
    const PID_IN_TOKEN: u32 = 1 << TOKEN_PID_SHIFT;

    fn qtd(ram: &mut [u8], at: u32, next: u32, token: u32, buffer: u32) {
        write(ram, at + QTD_NEXT, next);
        write(ram, at + QTD_ALTERNATE, LINK_TERMINATE);
        write(
            ram,
            at + QTD_TOKEN,
            token | TOKEN_ACTIVE | TOKEN_ERROR_COUNT,
        );
        write(ram, at + QTD_BUFFER, buffer);
        write(
            ram,
            at + QTD_BUFFER_1,
            (buffer & PAGE_ADDRESS_MASK) + PAGE_SIZE as u32,
        );
    }

    fn running_controller() -> Controller {
        let mut schedule = Schedule::new();
        let mut controller = Controller::new();
        controller.attach_peripheral(Speed::Full);
        controller.write(0x80, 0x10, &mut schedule);
        controller.write(0x31, 0x01, &mut schedule);
        controller.write(0x31, 0x00, &mut schedule);
        controller.words[ASYNC_LIST_ADDRESS] = QUEUE_HEAD;
        controller.write(0x10, (COMMAND_RUN | COMMAND_ASYNC) as u8, &mut schedule);
        controller
    }

    #[test]
    fn a_control_read_runs_through_the_async_schedule() {
        let mut ram = vec![0; RAM];
        let mut device = Ethernet::new();
        let mut scratch = vec![0; DMA_BUFFER_SIZE];
        let mut controller = running_controller();
        write(
            &mut ram,
            QUEUE_HEAD,
            QUEUE_HEAD | (LINK_TYPE_QH << LINK_TYPE_SHIFT),
        );
        write(
            &mut ram,
            QUEUE_HEAD + QH_CHARACTERISTICS,
            TOGGLE_CONTROL | (64 << MAX_PACKET_SHIFT),
        );
        write(&mut ram, QUEUE_HEAD + QH_OVERLAY + QTD_NEXT, SETUP_QTD);
        write(
            &mut ram,
            QUEUE_HEAD + QH_OVERLAY + QTD_ALTERNATE,
            LINK_TERMINATE,
        );
        ram[SETUP_BUFFER as usize..SETUP_BUFFER as usize + 8]
            .copy_from_slice(&[0x80, 6, 0, 1, 0, 0, 18, 0]);
        qtd(
            &mut ram,
            SETUP_QTD,
            DATA_QTD,
            PID_SETUP_TOKEN | (8 << TOKEN_TOTAL_SHIFT),
            SETUP_BUFFER,
        );
        qtd(
            &mut ram,
            DATA_QTD,
            STATUS_QTD,
            PID_IN_TOKEN | TOKEN_TOGGLE | (18 << TOKEN_TOTAL_SHIFT),
            DATA_BUFFER,
        );
        qtd(
            &mut ram,
            STATUS_QTD,
            LINK_TERMINATE,
            TOKEN_TOGGLE | TOKEN_INTERRUPT,
            0,
        );
        for _ in 0..3 {
            frame(&mut controller, &mut ram, &mut device, &mut scratch);
        }
        let start = DATA_BUFFER as usize;
        assert_eq!(&ram[start..start + 4], &[18, 1, 0x00, 0x02]);
        for descriptor in [SETUP_QTD, DATA_QTD, STATUS_QTD] {
            let token = read(&ram, descriptor + QTD_TOKEN);
            assert_eq!(token & (TOKEN_ACTIVE | TOKEN_HALTED), 0);
            assert_eq!((token >> TOKEN_TOTAL_SHIFT) & TOKEN_TOTAL_MASK, 0);
        }
        assert_ne!(controller.words[USB_STATUS] & STATUS_INTERRUPT, 0);
        assert_eq!(controller.words[FRAME_INDEX], 3 * MICROFRAMES_PER_FRAME);
    }

    #[test]
    fn a_stalled_request_halts_the_queue_and_raises_an_error() {
        let mut ram = vec![0; RAM];
        let mut device = Ethernet::new();
        let mut scratch = vec![0; DMA_BUFFER_SIZE];
        let mut controller = running_controller();
        write(
            &mut ram,
            QUEUE_HEAD,
            QUEUE_HEAD | (LINK_TYPE_QH << LINK_TYPE_SHIFT),
        );
        write(
            &mut ram,
            QUEUE_HEAD + QH_CHARACTERISTICS,
            TOGGLE_CONTROL | (64 << MAX_PACKET_SHIFT),
        );
        write(&mut ram, QUEUE_HEAD + QH_OVERLAY + QTD_NEXT, SETUP_QTD);
        ram[SETUP_BUFFER as usize..SETUP_BUFFER as usize + 8]
            .copy_from_slice(&[0xA1, 0x81, 0, 0, 0, 0, 6, 0]);
        qtd(
            &mut ram,
            SETUP_QTD,
            DATA_QTD,
            PID_SETUP_TOKEN | (8 << TOKEN_TOTAL_SHIFT),
            SETUP_BUFFER,
        );
        qtd(
            &mut ram,
            DATA_QTD,
            LINK_TERMINATE,
            PID_IN_TOKEN | (6 << TOKEN_TOTAL_SHIFT),
            DATA_BUFFER,
        );
        for _ in 0..3 {
            frame(&mut controller, &mut ram, &mut device, &mut scratch);
        }
        let token = read(&ram, DATA_QTD + QTD_TOKEN);
        assert_ne!(token & TOKEN_HALTED, 0);
        assert_eq!(token & TOKEN_ACTIVE, 0);
        assert_ne!(controller.words[USB_STATUS] & STATUS_ERROR, 0);
    }

    #[test]
    fn hostile_schedules_terminate_without_panicking() {
        let mut device = Ethernet::new();
        let mut scratch = vec![0; DMA_BUFFER_SIZE];
        let mut controller = running_controller();
        controller.words[USB_STATUS] |= STATUS_PERIODIC;
        for seed in 0..64u32 {
            let mut ram: Vec<u8> = (0..RAM as u32)
                .map(|index| (index.wrapping_mul(2_654_435_761).wrapping_add(seed) >> 13) as u8)
                .collect();
            controller.words[ASYNC_LIST_ADDRESS] = (seed * 0x1000) & LINK_ADDRESS_MASK;
            frame(&mut controller, &mut ram, &mut device, &mut scratch);
            frame(&mut controller, &mut [], &mut device, &mut scratch);
        }
    }
}
