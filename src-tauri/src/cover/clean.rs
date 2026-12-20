//! Tidy a web player's title and artist before the cover search (pure). YouTube titles carry
//! "(Official Video)", "[HD]" and the artist ("Joji - Glimpse of Us"), and the channel is often
//! "Joji - Topic" or "JojiVEVO"; the cover sources match on the clean song name.

/// Words that make a bracketed part of a title noise rather than part of the song's name.
const NOISE: [&str; 14] = [
    "official",
    "video",
    "audio",
    "lyric",
    "visuali",
    "mv",
    "m/v",
    "hd",
    "hq",
    "4k",
    "explicit",
    "full song",
    "clip",
    "music",
];

fn alnum(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Drop "(...)" and "[...]" groups that are noise ("(Official Video)", "[HD]"); keep the others ("(feat. X)", "(Live)").
fn strip_noise_groups(title: &str) -> String {
    let mut out = String::new();
    let mut chars = title.chars().peekable();
    while let Some(c) = chars.next() {
        let close = match c {
            '(' => ')',
            '[' => ']',
            _ => {
                out.push(c);
                continue;
            }
        };
        let mut inner = String::new();
        let mut closed = false;
        for d in chars.by_ref() {
            if d == close {
                closed = true;
                break;
            }
            inner.push(d);
        }
        let low = inner.to_lowercase();
        if closed && !NOISE.iter().any(|n| low.contains(n)) {
            out.push(c);
            out.push_str(&inner);
            out.push(close);
        } else if !closed {
            out.push(c);
            out.push_str(&inner);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clean_artist(artist: &str) -> String {
    let mut a = artist.trim().to_string();
    if let Some(i) = a.rfind(" - Topic") {
        a.truncate(i);
    }
    let low = a.to_lowercase();
    if low.ends_with("vevo") && a.len() > 4 {
        a.truncate(a.len() - 4);
    }
    a.trim().to_string()
}

/// The (title, artist) to search covers with.
pub fn clean(title: &str, artist: &str) -> (String, String) {
    let mut title = strip_noise_groups(title);
    let mut artist = clean_artist(artist);
    if let Some((a, b)) = title.split_once(" - ") {
        let (a, b) = (a.trim(), b.trim());
        let same = !artist.is_empty()
            && (alnum(&artist).contains(&alnum(a)) || alnum(a).contains(&alnum(&artist)));
        if !b.is_empty() && !a.is_empty() && (artist.is_empty() || same) {
            if artist.is_empty() {
                artist = a.to_string();
            }
            title = b.to_string();
        }
    }
    (title, artist)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_brackets_go_and_real_ones_stay() {
        assert_eq!(
            strip_noise_groups("Glimpse of Us (Official Video)"),
            "Glimpse of Us"
        );
        assert_eq!(strip_noise_groups("Song [HD] (Lyrics)"), "Song");
        assert_eq!(
            strip_noise_groups("Song (feat. Someone)"),
            "Song (feat. Someone)"
        );
        assert_eq!(
            strip_noise_groups("Song (Live at Wembley)"),
            "Song (Live at Wembley)"
        );
        assert_eq!(strip_noise_groups("Broken (bracket"), "Broken (bracket");
    }

    #[test]
    fn topic_and_vevo_channels_become_the_artist() {
        assert_eq!(clean_artist("Joji - Topic"), "Joji");
        assert_eq!(clean_artist("JojiVEVO"), "Joji");
        assert_eq!(clean_artist("Plain Artist"), "Plain Artist");
        assert_eq!(clean_artist("VEVO"), "VEVO");
    }

    #[test]
    fn the_artist_is_taken_out_of_the_title_when_it_matches_or_is_missing() {
        assert_eq!(
            clean("Joji - Glimpse of Us (Official Video)", "Joji - Topic"),
            ("Glimpse of Us".into(), "Joji".into())
        );
        assert_eq!(
            clean("Joji - Glimpse of Us", ""),
            ("Glimpse of Us".into(), "Joji".into())
        );
        assert_eq!(
            clean("Glimpse of Us", "Joji"),
            ("Glimpse of Us".into(), "Joji".into())
        );
    }

    #[test]
    fn a_dash_that_is_part_of_the_name_is_left_alone() {
        // The channel is not the part before the dash, so the title is not split.
        assert_eq!(
            clean("Song - Remix", "Some Label"),
            ("Song - Remix".into(), "Some Label".into())
        );
    }
}
