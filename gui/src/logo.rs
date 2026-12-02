use std::sync::{Arc, LazyLock};

use gpui::{Image, ImageFormat, Img, img, prelude::*, px};
use image::RgbaImage;

const LOGO_SVG: &[u8] = include_bytes!("../../docs/assets/logo.svg");
const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");
const TOOLBAR_LOGO_SIZE: f32 = 30.0;

static LOGO: LazyLock<Arc<Image>> =
    LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Svg, LOGO_SVG.to_vec())));

pub fn toolbar_logo() -> Img {
    img(LOGO.clone()).size(px(TOOLBAR_LOGO_SIZE)).flex_none()
}

pub fn window_icon() -> Option<Arc<RgbaImage>> {
    image::load_from_memory_with_format(ICON_PNG, image::ImageFormat::Png)
        .ok()
        .map(|decoded| Arc::new(decoded.into_rgba8()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_icon_decodes_as_a_square_image() {
        let icon = window_icon().unwrap();
        assert_eq!(icon.width(), icon.height());
        assert!(icon.width() > 0);
    }
}
