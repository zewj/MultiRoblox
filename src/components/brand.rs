//! The app's mark, after `assets/icon.png`: three windows, each one in front of the last.

use crate::theme::MARK;
use rune::{Color, El, el};

/// `size` is its width. The proportions are measured on the icon.
pub fn mark(size: f32) -> El {
    let (width, height, bar) = (size * 0.76, size * 0.61, size * 0.15);
    let windows = MARK.iter().zip([0.0, 0.12, 0.24]).map(|(colors, step)| {
        let [title, top, bottom] = colors.map(Color::srgb);
        el().absolute(size * step, size * step * 1.4)
            .size(width, height)
            .radius(size * 0.1)
            .clip_rounded(size * 0.1)
            .gradient(top, bottom)
            .child(el().absolute(0.0, 0.0).size(width, bar).fill(title))
    });
    el().size(size, size * 0.95).a11y_hidden().children(windows)
}
