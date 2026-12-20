//! Pure parts of the sleep timer.

/// The presets in minutes, in the order the hotkey cycles through them (then off).
pub const PRESETS: [u32; 5] = [15, 30, 45, 60, 90];

/// The volume goes down over this many seconds before the end.
pub const FADE_S: f64 = 30.0;

/// The next state when the key is pressed: off, 15, 30, 45, 60, 90, off...
pub fn next_preset(current: Option<u32>) -> Option<u32> {
    match current {
        None => Some(PRESETS[0]),
        Some(m) => PRESETS
            .iter()
            .position(|&p| p == m)
            .and_then(|i| PRESETS.get(i + 1))
            .copied(),
    }
}

/// The volume to set `left_s` seconds before the end, given the volume before the fade (a fraction).
pub fn fade_level(original: f32, left_s: f64) -> f32 {
    let k = (left_s / FADE_S).clamp(0.0, 1.0) as f32;
    original * k
}

/// "23m" for the chip and the caption (minutes round up), "40s" in the last minute.
pub fn label(left_s: u64) -> String {
    if left_s < 60 {
        format!("{left_s}s")
    } else {
        format!("{}m", left_s.div_ceil(60))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// VLC's own volume (1.0 = 100%, VLC allows up to 2.0).
    Vlc,
    /// The Windows master volume (1.0 = full).
    System,
}

/// The volume from before a fade; written to a small file so a crash mid-fade is undone at the next start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Saved {
    pub target: Target,
    pub level: f32,
}

pub fn render(s: &Saved) -> String {
    let t = match s.target {
        Target::Vlc => "vlc",
        Target::System => "system",
    };
    format!("{t} {}\n", s.level)
}

pub fn parse(text: &str) -> Option<Saved> {
    let mut it = text.split_whitespace();
    let target = match it.next()? {
        "vlc" => Target::Vlc,
        "system" => Target::System,
        _ => return None,
    };
    let level: f32 = it.next()?.parse().ok()?;
    (level.is_finite() && (0.0..=2.0).contains(&level)).then_some(Saved { target, level })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_cycle_through_and_back_to_off() {
        let mut cur = None;
        let mut seen = vec![];
        for _ in 0..6 {
            cur = next_preset(cur);
            seen.push(cur);
        }
        assert_eq!(
            seen,
            vec![Some(15), Some(30), Some(45), Some(60), Some(90), None]
        );
        assert_eq!(
            next_preset(Some(20)),
            None,
            "an unknown value ends the cycle"
        );
    }

    #[test]
    fn the_fade_is_flat_then_linear_to_zero() {
        assert_eq!(fade_level(0.8, 120.0), 0.8);
        assert_eq!(fade_level(0.8, 30.0), 0.8);
        assert!((fade_level(0.8, 15.0) - 0.4).abs() < 1e-6);
        assert_eq!(fade_level(0.8, 0.0), 0.0);
        assert_eq!(fade_level(0.8, -3.0), 0.0);
    }

    #[test]
    fn labels_round_minutes_up() {
        assert_eq!(label(23 * 60), "23m");
        assert_eq!(label(22 * 60 + 1), "23m");
        assert_eq!(label(59), "59s");
        assert_eq!(label(0), "0s");
    }

    #[test]
    fn the_saved_volume_round_trips_and_rubbish_is_refused() {
        for s in [
            Saved {
                target: Target::Vlc,
                level: 1.25,
            },
            Saved {
                target: Target::System,
                level: 0.37,
            },
        ] {
            assert_eq!(parse(&render(&s)), Some(s));
        }
        for bad in [
            "",
            "vlc",
            "vlc x",
            "radio 0.5",
            "system 7",
            "system NaN",
            "vlc -1",
        ] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }
}
