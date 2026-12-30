//! Custom animated background for the full-screen lyrics (Update 44): which file, how it is fitted,
//! how strong it is. Pure (names and numbers), so it is unit-tested. The file itself is read by the
//! webview through Tauri's asset protocol (`bgrun.rs` allows exactly the chosen file).

use std::path::Path;

use serde::Serialize;

pub mod bgrun;

/// How the picture or video fills the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// Cover the whole screen, cropping the overflow (the usual wallpaper behaviour).
    #[default]
    Fill,
    /// Show all of it, with bars where the shape differs.
    Fit,
    /// Stretch to the screen's shape, ignoring the proportions.
    Stretch,
    /// Original size in the middle.
    Center,
}

impl Fit {
    pub const ALL: [Fit; 4] = [Fit::Fill, Fit::Fit, Fit::Stretch, Fit::Center];

    pub fn key(self) -> &'static str {
        match self {
            Fit::Fill => "fill",
            Fit::Fit => "fit",
            Fit::Stretch => "stretch",
            Fit::Center => "center",
        }
    }

    pub fn parse(text: &str) -> Option<Fit> {
        let t = text.trim().to_ascii_lowercase();
        Fit::ALL.into_iter().find(|f| f.key() == t)
    }
}

/// What kind of file a background is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Image,
}

/// Video and picture types the webview plays. A GIF is a picture that moves.
pub fn kind_of(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "m4v" | "webm" | "mov" | "ogv" => Some(Kind::Video),
        "gif" | "png" | "jpg" | "jpeg" | "webp" | "avif" => Some(Kind::Image),
        _ => None,
    }
}

/// Opacity and dimming are percents.
pub fn clamp_percent(n: i64) -> u8 {
    n.clamp(0, 100) as u8
}

/// Blur radius in pixels.
pub const MAX_BLUR: u8 = 40;

pub fn clamp_blur(n: i64) -> u8 {
    n.clamp(0, i64::from(MAX_BLUR)) as u8
}

/// The defaults: visible but calm, so lyrics stay readable.
pub const DEFAULT_OPACITY: u8 = 70;
pub const DEFAULT_DIM: u8 = 35;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_told_apart_by_their_ending() {
        let k = |p: &str| kind_of(Path::new(p));
        assert_eq!(k("C:\\v\\loop.MP4"), Some(Kind::Video));
        assert_eq!(k("/home/me/a.webm"), Some(Kind::Video));
        assert_eq!(k("rain.gif"), Some(Kind::Image));
        assert_eq!(k("wall.JPG"), Some(Kind::Image));
        assert_eq!(k("song.mp3"), None);
        assert_eq!(k("noending"), None);
    }

    #[test]
    fn fit_is_parsed_and_numbers_are_clamped() {
        assert_eq!(Fit::parse(" Stretch "), Some(Fit::Stretch));
        assert_eq!(Fit::parse("zoom"), None);
        assert_eq!(Fit::default(), Fit::Fill);
        assert_eq!(clamp_percent(-5), 0);
        assert_eq!(clamp_percent(250), 100);
        assert_eq!(clamp_percent(40), 40);
        assert_eq!(clamp_blur(99), MAX_BLUR);
        assert_eq!(clamp_blur(-1), 0);
    }
}
