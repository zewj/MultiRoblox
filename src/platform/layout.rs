//! Where tiled windows go. Pure arithmetic, so it is tested on every system.

use crate::config::TileLayout;

/// A window on a monitor, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

const MIN_WIDTH: i32 = 200;
const MIN_HEIGHT: i32 = 150;
/// Leaves the title bar of the window behind visible.
const CASCADE_STEP: i32 = 32;

/// One rectangle per window, or `None` when they would be too small to use.
pub fn rects(area: Rect, count: usize, layout: TileLayout) -> Option<Vec<Rect>> {
    let count = i32::try_from(count).ok()?;
    if count == 0 {
        return Some(Vec::new());
    }
    match layout {
        TileLayout::Grid => {
            let columns = f64::from(count).sqrt().ceil() as i32;
            cells(area, count, columns)
        }
        TileLayout::SideBySide => cells(area, count, count),
        TileLayout::Cascade => cascade(area, count),
    }
}

fn cells(area: Rect, count: i32, columns: i32) -> Option<Vec<Rect>> {
    let rows = (count - 1) / columns + 1;
    if area.w / columns < MIN_WIDTH || area.h / rows < MIN_HEIGHT {
        return None;
    }
    let cell = |i: i32| {
        let (column, row) = (i % columns, i / columns);
        // Both edges come from the same formula, so rounding leaves no gaps.
        let (left, right) = (area.w * column / columns, area.w * (column + 1) / columns);
        let (top, bottom) = (area.h * row / rows, area.h * (row + 1) / rows);
        Rect {
            x: area.x + left,
            y: area.y + top,
            w: right - left,
            h: bottom - top,
        }
    };
    Some((0..count).map(cell).collect())
}

fn cascade(area: Rect, count: i32) -> Option<Vec<Rect>> {
    if area.w < MIN_WIDTH || area.h < MIN_HEIGHT {
        return None;
    }
    let w = (area.w * 3 / 5).max(MIN_WIDTH);
    let h = (area.h * 3 / 5).max(MIN_HEIGHT);
    // Each direction starts over when it runs out of room.
    let across = (area.w - w) / CASCADE_STEP + 1;
    let down = (area.h - h) / CASCADE_STEP + 1;
    let window = |i: i32| Rect {
        x: area.x + i % across * CASCADE_STEP,
        y: area.y + i % down * CASCADE_STEP,
        w,
        h,
    };
    Some((0..count).map(window).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    const FULL_HD: Rect = rect(0, 0, 1920, 1040);
    /// Full HD, a taller monitor to the left of the main one, an ultrawide and a small laptop.
    const AREAS: [Rect; 4] = [
        FULL_HD,
        rect(-1440, -300, 1440, 2520),
        rect(1920, 40, 3440, 1400),
        rect(0, 0, 1366, 728),
    ];

    fn inside(area: Rect, r: Rect) -> bool {
        r.x >= area.x
            && r.y >= area.y
            && r.x + r.w <= area.x + area.w
            && r.y + r.h <= area.y + area.h
    }

    fn overlap(a: Rect, b: Rect) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    #[test]
    fn every_window_fits_the_monitor_and_stays_usable() {
        for area in AREAS {
            for layout in TileLayout::ALL {
                for count in 0..=40 {
                    let Some(rects) = rects(area, count, layout) else {
                        continue;
                    };
                    assert_eq!(rects.len(), count);
                    for r in rects {
                        assert!(inside(area, r), "{layout:?} {count} {r:?} in {area:?}");
                        assert!(r.w >= MIN_WIDTH && r.h >= MIN_HEIGHT, "{layout:?} {r:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn tiled_windows_never_overlap() {
        for area in AREAS {
            for layout in [TileLayout::Grid, TileLayout::SideBySide] {
                for rects in (1..=40).filter_map(|count| rects(area, count, layout)) {
                    for (i, a) in rects.iter().enumerate() {
                        for b in &rects[i + 1..] {
                            assert!(!overlap(*a, *b), "{layout:?} {a:?} {b:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_full_grid_leaves_no_gaps() {
        let area = rect(0, 0, 1921, 1043);
        let grid = rects(area, 9, TileLayout::Grid).unwrap();
        let covered: i32 = grid.iter().map(|r| r.w * r.h).sum();
        assert_eq!(covered, area.w * area.h);
        assert_eq!(rects(FULL_HD, 1, TileLayout::Grid), Some(vec![FULL_HD]));
        assert_eq!(
            rects(FULL_HD, 2, TileLayout::SideBySide),
            Some(vec![rect(0, 0, 960, 1040), rect(960, 0, 960, 1040)])
        );
    }

    #[test]
    fn too_many_windows_are_refused_instead_of_shrunk() {
        assert!(rects(FULL_HD, 9, TileLayout::SideBySide).is_some());
        assert_eq!(rects(FULL_HD, 10, TileLayout::SideBySide), None);
        assert!(rects(FULL_HD, 36, TileLayout::Grid).is_some());
        assert_eq!(rects(FULL_HD, 100, TileLayout::Grid), None);
        assert_eq!(rects(rect(0, 0, 199, 900), 1, TileLayout::Cascade), None);
        assert_eq!(rects(FULL_HD, usize::MAX, TileLayout::Grid), None);
    }

    #[test]
    fn a_cascade_steps_down_and_starts_over_at_the_edge() {
        let windows = rects(FULL_HD, 40, TileLayout::Cascade).unwrap();
        assert_eq!((windows[0].x, windows[0].y), (0, 0));
        assert_eq!((windows[1].x, windows[1].y), (32, 32));
        // 416 pixels of room below hold 14 steps, 768 beside hold 25.
        assert_eq!((windows[13].y, windows[14].y), (416, 0));
        assert_eq!((windows[24].x, windows[25].x), (768, 0));
        for (i, a) in windows.iter().enumerate() {
            assert!(!windows[i + 1..].contains(a), "{a:?} hides another window");
        }
    }
}
