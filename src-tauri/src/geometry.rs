//! Window placement maths: keeps a saved note on a screen that still exists.
//! Pure functions in physical pixels, so they are easy to test.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// The part of a note that must stay on screen so it can still be grabbed.
const MIN_VISIBLE_W: i32 = 96;
const MIN_VISIBLE_H: i32 = 40;

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    fn right(&self) -> i32 {
        self.x.saturating_add(self.w)
    }

    fn bottom(&self) -> i32 {
        self.y.saturating_add(self.h)
    }

    /// Area of the overlap with `other` (0 when they do not touch).
    pub fn overlap(&self, other: &Rect) -> i64 {
        let w = (self.right().min(other.right()) - self.x.max(other.x)).max(0);
        let h = (self.bottom().min(other.bottom()) - self.y.max(other.y)).max(0);
        i64::from(w) * i64::from(h)
    }
}

/// Returns a rectangle that is usable on one of `areas` (the monitors' work areas,
/// primary first). A rectangle that is already reachable is returned unchanged;
/// otherwise it is moved (and shrunk if needed) onto the area it overlaps most,
/// or the first area when it overlaps none.
pub fn fit_on_screen(r: Rect, areas: &[Rect]) -> Rect {
    let Some(first) = areas.first() else {
        return r;
    };
    let reachable = areas.iter().any(|a| {
        let w = r.right().min(a.right()) - r.x.max(a.x);
        let top_inside = r.y >= a.y && r.y <= a.bottom() - MIN_VISIBLE_H;
        w >= MIN_VISIBLE_W.min(r.w) && top_inside && r.w <= a.w && r.h <= a.h
    });
    if reachable {
        return r;
    }
    let target = areas
        .iter()
        .filter(|a| r.overlap(a) > 0)
        .max_by_key(|a| r.overlap(a))
        .unwrap_or(first);
    let w = r.w.min(target.w).max(1);
    let h = r.h.min(target.h).max(1);
    Rect {
        x: r.x.clamp(target.x, target.right() - w),
        y: r.y.clamp(target.y, target.bottom() - h),
        w,
        h,
    }
}

/// Centres a `w` x `h` rectangle in `area`, shifted by `step` pixels for each of
/// the previous notes (wrapping after eight) so new notes do not hide each other.
pub fn cascade_in(area: Rect, w: i32, h: i32, index: usize, step: i32) -> Rect {
    let shift = (index % 8) as i32 * step;
    Rect {
        x: area.x + (area.w - w) / 2 + shift,
        y: area.y + (area.h - h) / 2 + shift,
        w,
        h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Rect = Rect {
        x: 0,
        y: 0,
        w: 1920,
        h: 1040,
    };
    const B: Rect = Rect {
        x: 1920,
        y: 0,
        w: 2560,
        h: 1400,
    };

    #[test]
    fn reachable_note_is_unchanged() {
        let r = Rect::new(100, 100, 320, 320);
        assert_eq!(fit_on_screen(r, &[A]), r);
    }

    #[test]
    fn note_on_second_monitor_stays_there() {
        let r = Rect::new(2500, 300, 400, 400);
        assert_eq!(fit_on_screen(r, &[A, B]), r);
    }

    #[test]
    fn note_from_removed_monitor_moves_to_primary() {
        let r = Rect::new(2500, 300, 400, 400);
        let f = fit_on_screen(r, &[A]);
        assert_eq!(f, Rect::new(1520, 300, 400, 400));
    }

    #[test]
    fn far_off_screen_note_is_pulled_back() {
        let r = Rect::new(-5000, -3000, 320, 320);
        assert_eq!(fit_on_screen(r, &[A]), Rect::new(0, 0, 320, 320));
    }

    #[test]
    fn title_bar_below_the_screen_is_pulled_up() {
        let r = Rect::new(100, 1030, 320, 320);
        let f = fit_on_screen(r, &[A]);
        assert_eq!(f.y, 1040 - 320);
    }

    #[test]
    fn oversized_note_is_shrunk() {
        let r = Rect::new(0, 0, 5000, 5000);
        assert_eq!(fit_on_screen(r, &[A]), A);
    }

    #[test]
    fn no_monitors_leaves_it_alone() {
        let r = Rect::new(-10, -10, 100, 100);
        assert_eq!(fit_on_screen(r, &[]), r);
    }

    #[test]
    fn cascade_centres_then_steps() {
        let c0 = cascade_in(A, 320, 320, 0, 28);
        assert_eq!((c0.x, c0.y), (800, 360));
        let c1 = cascade_in(A, 320, 320, 1, 28);
        assert_eq!((c1.x, c1.y), (828, 388));
        assert_eq!(cascade_in(A, 320, 320, 8, 28), c0);
    }
}
