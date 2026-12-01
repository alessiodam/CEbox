#![no_main]

use cebox_core::peripherals::{Bridge, control_reply};
use libfuzzer_sys::fuzz_target;

const CHUNK: usize = 64;
const TICK_MARK: u8 = 0xA5;

fuzz_target!(|data: &[u8]| {
    let _ = control_reply(data, data.first().copied().unwrap_or(0), data);
    let mut bridge = Bridge::new(true);
    for chunk in data.chunks(CHUNK) {
        bridge.from_calculator(chunk);
        if chunk.first() == Some(&TICK_MARK) {
            bridge.tick();
        }
        for frame in bridge.take_network() {
            bridge.from_network(&frame);
        }
        while bridge.next_transfer().is_some() {}
        let _ = bridge.take_line_change();
    }
    bridge.from_network(data);
    bridge.tick();
    bridge.detach();
});
