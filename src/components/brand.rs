//! The app's mark, the same picture as its Windows icon.

use rune::{El, ImageLimits, Pixels, el, raster_rgba_contain};
use std::sync::LazyLock;

/// Large enough for the top bar on a screen at 400%.
const SIDE: u32 = 96;

static MARK: LazyLock<Pixels> = LazyLock::new(|| {
    let png = include_bytes!("../../assets/icon.png");
    let (width, height, rgba) = raster_rgba_contain(png, SIDE, SIDE, ImageLimits::default())
        .expect("the embedded icon is a valid PNG");
    Pixels::from_rgba(width, height, rgba)
});

pub fn mark(size: f32) -> El {
    el().size(size, size).pixels(&MARK).a11y_hidden()
}
