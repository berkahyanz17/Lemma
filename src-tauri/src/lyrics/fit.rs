//! "Is this search hit the song we mean?" Shared by the lyrics and cover lookups. Pure.
//!
//! Matching is deliberately forgiving about decoration ("(Remastered)", "- Single", "feat. X")
//! and deliberately strict about a different *version* of the song (live, remix, acoustic,
//! instrumental, karaoke, a cover, sped up...), because those are the hits that give the wrong
//! lyrics timing or a cover that looks nothing like the original.

/// Lowercase letters and digits only, so "Halo (Live)" and "halo - live" compare alike.
pub fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Words that mark a different version of a song rather than a decoration of the same one.
const VERSION_WORDS: &[&str] = &[
    "live",
    "remix",
    "acoustic",
    "instrumental",
    "karaoke",
    "cover",
    "demo",
    "sped",
    "slowed",
    "reverb",
    "nightcore",
    "unplugged",
    "mashup",
    "bootleg",
];

/// The version markers in a title, sorted ("Halo (Live) - Remix" gives ["live", "remix"]).
fn version_marks(s: &str) -> Vec<String> {
    let mut v: Vec<String> = s
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| VERSION_WORDS.contains(w))
        .map(str::to_string)
        .collect();
    v.sort();
    v
}

/// One title says "live" / "remix" / ... more often than the other does.
pub fn version_mismatch(a: &str, b: &str) -> bool {
    version_marks(a) != version_marks(b)
}

/// Equal, or one contains the other (store titles carry "(Remastered)", "- Single"...), and not
/// a different version of the song.
pub fn similar(a: &str, b: &str) -> bool {
    let (na, nb) = (norm(a), norm(b));
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    if version_mismatch(a, b) {
        return false;
    }
    na == nb || (na.len().min(nb.len()) >= 3 && (na.contains(&nb) || nb.contains(&na)))
}

/// "A, B", "A & B", "A feat. B", "A x B" -> ["A, B ...", "A", "B"]: the whole text first, then each name.
fn names(artist: &str) -> Vec<String> {
    const SEPS: [&str; 10] = [
        ", ",
        " & ",
        "; ",
        " feat. ",
        " feat ",
        " ft. ",
        " featuring ",
        " x ",
        " and ",
        " + ",
    ];
    // ASCII lowercase keeps byte offsets, and the separators are ASCII, so every cut is a char boundary.
    let lower = artist.to_ascii_lowercase();
    let mut out = vec![artist.trim().to_string()];
    let mut start = 0;
    loop {
        let next = SEPS
            .iter()
            .filter_map(|sep| lower[start..].find(sep).map(|i| (start + i, sep.len())))
            .min_by_key(|(i, _)| *i);
        match next {
            Some((i, len)) => {
                out.push(artist[start..i].trim().to_string());
                start = i + len;
            }
            None => {
                out.push(artist[start..].trim().to_string());
                break;
            }
        }
    }
    out.retain(|n| !n.is_empty());
    out.dedup();
    out
}

/// The hit's artist is the wanted artist, or one of several artists on either side
/// ("Daft Punk" fits "Daft Punk feat. Pharrell"; "Pharrell Williams" fits it too).
pub fn artist_fits(hit: &str, wanted: &str) -> bool {
    if similar(hit, wanted) {
        return true;
    }
    let (hn, wn) = (names(hit), names(wanted));
    hn.iter().any(|h| wn.iter().any(|w| similar(h, w)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_match_loosely_but_not_too_loosely() {
        assert!(similar("Halo", "halo (Remastered 2009)"));
        assert!(similar("Hey Jude - Remastered 2015", "Hey Jude"));
        assert!(!similar("Halo", "Hello"));
        assert!(!similar("", "Halo"));
        assert!(!similar("Go", "Gone")); // too short for "contains"
    }

    #[test]
    fn a_different_version_is_not_the_same_song() {
        assert!(!similar("Halo", "Halo (Live)"));
        assert!(!similar("Halo - Acoustic", "Halo"));
        assert!(!similar("Halo", "Halo (Karaoke Version)"));
        assert!(!similar("Halo (Sped Up)", "Halo"));
        assert!(!similar("Song (Remix)", "Song"));
        // both are the same kind of version
        assert!(similar("Halo (Live)", "Halo - Live"));
        // a title that simply contains the word, on both sides
        assert!(similar("Live Forever", "Live Forever (Remastered)"));
        assert!(!similar("Live Forever", "Live Forever (Live)"));
        // a longer word is not a marker
        assert!(similar("Alive", "Alive (Remastered)"));
    }

    #[test]
    fn artists_with_several_names_fit_each_other() {
        assert!(artist_fits("Daft Punk", "Daft Punk"));
        assert!(artist_fits(
            "Daft Punk",
            "Daft Punk feat. Pharrell Williams"
        ));
        assert!(artist_fits(
            "Daft Punk, Pharrell Williams",
            "Pharrell Williams"
        ));
        assert!(artist_fits("Simon & Garfunkel", "Simon"));
        assert!(!artist_fits("Coldplay", "Daft Punk"));
        assert!(!artist_fits("", "Daft Punk"));
    }

    #[test]
    fn names_split_on_the_usual_separators() {
        assert_eq!(names("A"), vec!["A".to_string()]);
        let n = names("A, B & C");
        assert!(
            n.contains(&"A".to_string())
                && n.contains(&"B".to_string())
                && n.contains(&"C".to_string())
        );
        let n = names("Ed Sheeran feat. Justin Bieber");
        assert!(n.contains(&"Ed Sheeran".to_string()) && n.contains(&"Justin Bieber".to_string()));
    }
}
