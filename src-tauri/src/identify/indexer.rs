//! Learn one song for the local identifier (Update 37): decode the whole file, make its landmarks
//! and store them. Pure apart from reading the file; `indexrun.rs` decides which files and when.

use std::fs;
use std::path::Path;

use crate::fingerprint::decode::decode;
use crate::identify::landmark::{hashes, to_mono_8k};
use crate::identify::lmkstore::{save, Known, Song};

/// Longest file read (seconds); longer ones are indexed up to here.
const MAX_SECONDS: u32 = 900;
/// A file with fewer landmarks than this is nearly silent or too short to match anything.
const MIN_HASHES: usize = 50;

/// "Artist - Song" file names give both; otherwise only a title.
pub fn names_for(display: &str) -> (String, String) {
    let stem = crate::library::batch::strip_audio_ext(display);
    let (title, artist) = crate::cover::clean::clean(stem, "");
    (title, artist)
}

/// `Ok(true)` = learned now, `Ok(false)` = already stored for this file size.
/// `known` is what is stored already (`Known::load(dir)`); it is kept up to date.
pub fn index_file(
    dir: &Path,
    known: &mut Known,
    file: &Path,
    display: &str,
) -> Result<bool, String> {
    let size = fs::metadata(file).map_err(|e| e.to_string())?.len();
    let path = file.to_string_lossy().to_string();
    if known.is_current(&path, size) {
        return Ok(false);
    }
    let d = decode(file, MAX_SECONDS)?;
    let pcm: Vec<f32> = d.samples.iter().map(|&s| f32::from(s) / 32768.0).collect();
    let h = hashes(&to_mono_8k(&pcm, d.channels as usize, d.sample_rate));
    if h.len() < MIN_HASHES {
        return Err("too little sound to learn".into());
    }
    let (title, artist) = names_for(display);
    save(
        dir,
        known,
        &Song {
            path,
            size,
            title,
            artist,
        },
        &h,
    )?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identify::landmark::tests::song;
    use crate::identify::lmkstore::find;
    use crate::identify::wav::mono_wav;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("lemma-idx-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn file_names_give_title_and_artist() {
        assert_eq!(
            names_for("Joji - Glimpse of Us.mp3"),
            ("Glimpse of Us".into(), "Joji".into())
        );
        assert_eq!(names_for("Afterthought.flac"), ("Afterthought".into(), "".into()));
    }

    #[test]
    fn a_wav_file_is_learned_once_and_then_found_by_a_clip() {
        let dir = tmp("wav");
        let rate = 22_050;
        let stereo = song(31, 40, rate);
        let mono: Vec<i16> = stereo
            .chunks(2)
            .map(|c| (c[0] * 20000.0) as i16)
            .collect();
        let file = dir.join("Band - Tune.wav");
        fs::write(&file, mono_wav(&mono, rate)).unwrap();
        let store = dir.join("lmk");
        let mut known = Known::load(&store);
        assert_eq!(index_file(&store, &mut known, &file, "Band - Tune.wav"), Ok(true));
        assert_eq!(index_file(&store, &mut known, &file, "Band - Tune.wav"), Ok(false));
        let mut again = Known::load(&store);
        assert_eq!(index_file(&store, &mut again, &file, "Band - Tune.wav"), Ok(false));

        let start = 12 * rate as usize * 2;
        let clip = &stereo[start..start + 10 * rate as usize * 2];
        let h = hashes(&to_mono_8k(clip, 2, rate));
        let (s, _) = find(&store, &h).expect("found");
        assert_eq!((s.title.as_str(), s.artist.as_str()), ("Tune", "Band"));
        assert!(index_file(&store, &mut known, &dir.join("missing.mp3"), "x").is_err());
    }

    /// Real mp3/m4a/flac/ogg made with ffmpeg: each can be learned (skipped without LEMMA_TEST_AUDIO).
    #[test]
    fn real_files_can_be_learned() {
        let Ok(audio) = std::env::var("LEMMA_TEST_AUDIO") else {
            return;
        };
        let store = tmp("real");
        for name in ["t.mp3", "t.m4a", "t.flac", "t.ogg"] {
            let file = Path::new(&audio).join(name);
            let r = index_file(&store, &mut Known::default(), &file, name);
            assert_eq!(r, Ok(true), "{name}");
        }
    }
}
