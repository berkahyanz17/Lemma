//! Native Wayland on compositors with layer-shell (Update 49: KDE Plasma, Sway, Hyprland).
//! GNOME has no layer-shell and stays on XWayland (Update 50: same pointer handling, no layer).
//!
//! Wayland does not tell an app where the pointer is, so the overlay cannot poll it as it does
//! elsewhere; XWayland only knows while the pointer is over one of its own windows. Instead the
//! window's input area is set to the islands themselves: the pointer entering the window means it
//! is over an island, and everywhere else clicks go to what is below.

use std::sync::atomic::{AtomicBool, Ordering};

use gtk::cairo::{RectangleInt, Region};
use gtk::prelude::*;
use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::shell::hit::Rect;

static ACTIVE: AtomicBool = AtomicBool::new(false);
/// XWayland with the input area on the islands, without layer-shell.
static REGION: AtomicBool = AtomicBool::new(false);
static OVER: AtomicBool = AtomicBool::new(false);

/// Should GTK be left on Wayland? Only on desktops whose compositor has layer-shell.
pub fn wants_native(desktop: &str, wayland: bool) -> bool {
    wayland
        && desktop.split(':').any(|d| {
            ["kde", "sway", "hyprland"]
                .iter()
                .any(|known| d.eq_ignore_ascii_case(known))
        })
}

/// GNOME on Wayland: Lemma runs through XWayland there, which cannot poll the pointer.
pub fn is_gnome_wayland(desktop: &str, wayland: bool) -> bool {
    wayland && desktop.split(':').any(|d| d.eq_ignore_ascii_case("gnome"))
}

/// The whole canvas except the islands: the input area while the pointer rests on an island in
/// click-through mode. Clicks on the island pass through, and moving off it is noticed at once, which
/// needs no timer and no second look (Update 54: Wayland only tells where the pointer is when it moves).
pub fn around(islands: &[(i32, i32, i32, i32)], size: (i32, i32)) -> Vec<(i32, i32, i32, i32)> {
    let mut free = vec![(0, 0, size.0, size.1)];
    for &(hx, hy, hw, hh) in islands {
        let (hr, hb) = (hx + hw, hy + hh);
        let mut left = Vec::new();
        for (x, y, w, h) in free {
            let (r, b) = (x + w, y + h);
            if hx >= r || hr <= x || hy >= b || hb <= y {
                left.push((x, y, w, h));
                continue;
            }
            let (top, bottom) = (y.max(hy), b.min(hb));
            for (px, py, pr, pb) in [
                (x, y, r, top),
                (x, bottom, r, b),
                (x, top, hx, bottom),
                (hr, top, r, bottom),
            ] {
                if pr > px && pb > py {
                    left.push((px, py, pr - px, pb - py));
                }
            }
        }
        free = left;
    }
    free
}

/// The areas `(x, y, width, height)` that take the mouse, in window coordinates.
pub fn input_area(
    rects: &[Rect],
    click_through: bool,
    panel_open: bool,
    size: (i32, i32),
) -> Vec<(i32, i32, i32, i32)> {
    if panel_open {
        return vec![(0, 0, size.0, size.1)];
    }
    if click_through {
        return Vec::new();
    }
    rects
        .iter()
        .filter(|r| r.w > 0.0 && r.h > 0.0)
        .map(|r| {
            let (x, y) = (r.x.floor() as i32, r.y.floor() as i32);
            let right = (r.x + r.w).ceil() as i32;
            let bottom = (r.y + r.h).ceil() as i32;
            (x, y, right - x, bottom - y)
        })
        .collect()
}

/// Is the island a layer-shell surface?
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Is hover and click-through done through the window's input area?
pub fn follows_pointer() -> bool {
    active() || REGION.load(Ordering::Relaxed)
}

/// Is the pointer over an island?
pub fn over() -> bool {
    OVER.load(Ordering::Relaxed)
}

/// Turn the island's window into a layer-shell surface on the top edge. Main thread only, before
/// the window is shown. False (nothing changed) on X11 or without layer-shell.
pub fn init(window: &gtk::ApplicationWindow, width: i32, height: i32) -> bool {
    if !gtk_layer_shell::is_supported() || window.is_realized() {
        return false;
    }
    window.init_layer_shell();
    window.set_namespace("lemma");
    // "Top", not "Overlay": fullscreen windows then cover the island, as it should.
    window.set_layer(Layer::Top);
    window.set_anchor(Edge::Top, true);
    // Sit at the very edge, also where a panel reserves it.
    window.set_exclusive_zone(-1);
    window.set_keyboard_mode(KeyboardMode::None);
    window.set_size_request(width, height);
    watch_pointer(window);
    ACTIVE.store(true, Ordering::Relaxed);
    true
}

/// For a plain (XWayland) window: hover and clicks through its input area. Main thread only.
pub fn use_input_region(window: &gtk::ApplicationWindow) {
    window.add_events(
        gtk::gdk::EventMask::ENTER_NOTIFY_MASK | gtk::gdk::EventMask::LEAVE_NOTIFY_MASK,
    );
    watch_pointer(window);
    REGION.store(true, Ordering::Relaxed);
}

fn watch_pointer(window: &gtk::ApplicationWindow) {
    window.connect_enter_notify_event(|_, _| {
        OVER.store(true, Ordering::Relaxed);
        gtk::glib::Propagation::Proceed
    });
    window.connect_leave_notify_event(|_, event| {
        // "Inferior": the pointer moved into the web view, still inside the window.
        if event.detail() != gtk::gdk::NotifyType::Inferior {
            OVER.store(false, Ordering::Relaxed);
        }
        gtk::glib::Propagation::Proceed
    });
}

/// `side`: -1 flush left, 0 centred, 1 flush right.
pub fn set_side(window: &gtk::ApplicationWindow, side: i32) {
    window.set_anchor(Edge::Left, side < 0);
    window.set_anchor(Edge::Right, side > 0);
}

/// Move to the monitor whose top-left corner (in physical pixels) is `origin`.
pub fn set_monitor(window: &gtk::ApplicationWindow, origin: (i32, i32)) {
    let display = window.display();
    let found = (0..display.n_monitors())
        .filter_map(|i| display.monitor(i))
        .find(|m| {
            let (g, scale) = (m.geometry(), m.scale_factor());
            (g.x() * scale, g.y() * scale) == origin
        });
    if let Some(monitor) = found {
        window.set_monitor(&monitor);
    }
}

pub fn set_input(window: &gtk::ApplicationWindow, area: &[(i32, i32, i32, i32)]) {
    let rects: Vec<RectangleInt> = area
        .iter()
        .map(|&(x, y, w, h)| RectangleInt::new(x, y, w, h))
        .collect();
    window.input_shape_combine_region(Some(&Region::create_rectangles(&rects)));
    // Nothing takes the mouse: no "leave" will come.
    if area.is_empty() {
        OVER.store(false, Ordering::Relaxed);
    }
}

/// The setup forms need the keyboard; otherwise the island never takes it.
pub fn set_keyboard(window: &gtk::ApplicationWindow, on: bool) {
    window.set_keyboard_mode(if on {
        KeyboardMode::OnDemand
    } else {
        KeyboardMode::None
    });
}

/// GNOME only: mutter doesn't look again at what is under the pointer when just the input area
/// changes, so clicks into a new gap go nowhere. A change of size makes it look: one pixel taller
/// while dimmed, and back.
pub fn look_again(window: &gtk::ApplicationWindow, width: i32, height: i32, dimmed: bool) {
    let height = height + i32::from(dimmed);
    window.set_size_request(width, height);
    window.resize(width, height);
}

pub fn forget_pointer() {
    OVER.store(false, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_desktops_with_layer_shell_go_native() {
        assert!(wants_native("KDE", true));
        assert!(wants_native("sway", true));
        assert!(wants_native("Hyprland", true));
        assert!(!wants_native("ubuntu:GNOME", true), "no layer-shell");
        assert!(!wants_native("KDE", false), "an X11 session");
        assert!(!wants_native("", true));
    }

    #[test]
    fn only_gnome_on_wayland_needs_the_input_area_under_xwayland() {
        assert!(is_gnome_wayland("ubuntu:GNOME", true));
        assert!(is_gnome_wayland("GNOME", true));
        assert!(!is_gnome_wayland("ubuntu:GNOME", false), "an X11 session");
        assert!(!is_gnome_wayland("KDE", true));
        assert!(!is_gnome_wayland("", true));
    }

    #[test]
    fn around_is_the_canvas_without_the_islands() {
        let covers = |a: &[(i32, i32, i32, i32)], px, py| {
            a.iter()
                .filter(|&&(x, y, w, h)| px >= x && px < x + w && py >= y && py < y + h)
                .count()
        };
        let islands = [(10, 5, 20, 10), (25, 5, 20, 10), (90, 0, 30, 8)];
        let area = around(&islands, (100, 50));
        for px in 0..100 {
            for py in 0..50 {
                let on_island = covers(&islands, px, py) > 0;
                assert_eq!(covers(&area, px, py), usize::from(!on_island), "{px},{py}");
            }
        }
    }

    #[test]
    fn the_mouse_goes_to_the_islands_only() {
        let pill = Rect {
            x: 10.5,
            y: 0.0,
            w: 100.0,
            h: 40.2,
        };
        let rects = [pill, Rect::default()];
        let size = (860, 290);
        assert_eq!(input_area(&rects, false, false, size), [(10, 0, 101, 41)]);
        assert!(input_area(&rects, true, false, size).is_empty());
        // A setup form takes the whole window, also in click-through mode.
        assert_eq!(input_area(&rects, true, true, size), [(0, 0, 860, 290)]);
        assert!(input_area(&[], false, false, size).is_empty());
    }
}
