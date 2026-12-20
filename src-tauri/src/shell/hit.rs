//! Where the island accepts the mouse. Pure, so it is tested here; `overlay.rs` keeps the list
//! the UI sends (one rectangle per pill) and asks it on every cursor tick.

use serde::Deserialize;

/// Region of the window (logical px) that should receive mouse input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn contains(&self, px: f64, py: f64) -> bool {
        self.near(px, py, 0.0)
    }

    /// Inside the rectangle grown by `margin` on every side. An empty rect is never near.
    pub fn near(&self, px: f64, py: f64, margin: f64) -> bool {
        self.w > 0.0
            && px >= self.x - margin
            && px <= self.x + self.w + margin
            && py >= self.y - margin
            && py <= self.y + self.h + margin
    }
}

/// The cursor is inside any of the rectangles.
pub fn any_contains(rects: &[Rect], px: f64, py: f64) -> bool {
    rects.iter().any(|r| r.contains(px, py))
}

/// The cursor is within `margin` of any of the rectangles.
pub fn any_near(rects: &[Rect], px: f64, py: f64, margin: f64) -> bool {
    rects.iter().any(|r| r.near(px, py, margin))
}

/// Nothing to hover: no rectangle, or only empty ones.
pub fn is_empty(rects: &[Rect]) -> bool {
    rects.iter().all(|r| r.w <= 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f64, w: f64) -> Rect {
        Rect {
            x,
            y: 0.0,
            w,
            h: 50.0,
        }
    }

    #[test]
    fn any_pill_counts_and_the_gap_between_two_does_not() {
        let rects = [r(0.0, 100.0), r(200.0, 100.0)];
        assert!(any_contains(&rects, 50.0, 10.0));
        assert!(any_contains(&rects, 250.0, 10.0));
        assert!(
            !any_contains(&rects, 150.0, 10.0),
            "the gap is click-through"
        );
        assert!(!any_contains(&rects, 50.0, 80.0));
    }

    #[test]
    fn near_uses_the_margin_and_empty_rects_are_never_near() {
        let rects = [r(0.0, 100.0), Rect::default()];
        assert!(any_near(&rects, 150.0, 10.0, 120.0));
        assert!(!any_near(&rects, 400.0, 10.0, 120.0));
        assert!(!any_near(&[Rect::default()], 0.0, 0.0, 120.0));
    }

    #[test]
    fn no_rects_or_only_empty_ones_is_empty() {
        assert!(is_empty(&[]));
        assert!(is_empty(&[Rect::default()]));
        assert!(!is_empty(&[r(0.0, 10.0)]));
    }

    #[test]
    fn rects_come_from_json_as_the_ui_sends_them() {
        let v: Vec<Rect> = serde_json::from_str(r#"[{"x":1,"y":2,"w":3,"h":4}]"#).unwrap();
        assert_eq!(
            v,
            vec![Rect {
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0
            }]
        );
    }
}
