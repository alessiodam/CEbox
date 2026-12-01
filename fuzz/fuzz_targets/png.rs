#![no_main]

use cebox::script::image;
use cebox_core::LCD_PIXELS;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(decoded) = image::decode(data) {
        assert_eq!(decoded.pixels.len(), decoded.width * decoded.height);
        let screen = vec![0u32; LCD_PIXELS];
        let _ = image::differing_fraction(&decoded, &screen);
        let _ = image::difference_pixels(&decoded, &screen);
    }
});
