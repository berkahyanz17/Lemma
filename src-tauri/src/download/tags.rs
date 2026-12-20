//! Tags for the m4a files yt-dlp saves (it runs without ffmpeg, so they come with none).
//!
//! A small MP4 metadata writer, std only: it puts title, artist, album and cover art into the
//! `moov/udta/meta/ilst` atom, which is where iTunes, phones, VLC and Windows read them. The audio
//! is not touched and the file stays an m4a. Pure (bytes in, bytes out) apart from `write_file`.
//!
//! Adding bytes to `moov` moves everything after it, so when `moov` comes before the audio
//! (`mdat`) the chunk offsets in `stco`/`co64` are shifted by the same amount. Files it can't be
//! sure about (fragments with absolute offsets, a `mfra` index, damaged boxes) are refused and
//! left exactly as they were.

use std::fs;
use std::path::Path;

/// What to write. Empty text is skipped.
pub struct Tags<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    /// JPEG or PNG bytes.
    pub cover: Option<&'a [u8]>,
}

const MAX_FILE_BYTES: u64 = 200 * 1024 * 1024;
const MAX_COVER_BYTES: usize = 5 * 1024 * 1024;

#[derive(Clone, Copy, Debug)]
struct Bx {
    start: usize,
    end: usize,
    /// Length of the header (8, or 16 with a 64-bit size).
    head: usize,
    kind: [u8; 4],
}

impl Bx {
    fn payload(&self) -> (usize, usize) {
        (self.start + self.head, self.end)
    }
}

/// The boxes laid end to end in `data[from..to]`.
fn boxes(data: &[u8], from: usize, to: usize) -> Result<Vec<Bx>, String> {
    let mut out = Vec::new();
    let mut at = from;
    while at < to {
        if to - at < 8 {
            return Err("a box is cut short".into());
        }
        let size32 = u32::from_be_bytes(data[at..at + 4].try_into().unwrap());
        let kind: [u8; 4] = data[at + 4..at + 8].try_into().unwrap();
        let (head, size) = match size32 {
            0 => (8, (to - at) as u64),
            1 => {
                if to - at < 16 {
                    return Err("a box is cut short".into());
                }
                (
                    16,
                    u64::from_be_bytes(data[at + 8..at + 16].try_into().unwrap()),
                )
            }
            n => (8, u64::from(n)),
        };
        if size < head as u64 || size > (to - at) as u64 {
            return Err("a box has a wrong size".into());
        }
        let end = at + size as usize;
        out.push(Bx {
            start: at,
            end,
            head,
            kind,
        });
        at = end;
    }
    Ok(out)
}

fn make_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(payload.len() + 8);
    v.extend_from_slice(&((payload.len() + 8) as u32).to_be_bytes());
    v.extend_from_slice(kind);
    v.extend_from_slice(payload);
    v
}

/// An `ilst` item: `<kind>` holding one `data` box. `flags` says what the bytes are (1 text, 13 JPEG, 14 PNG).
fn item(kind: &[u8; 4], flags: u8, bytes: &[u8]) -> Vec<u8> {
    let mut data = vec![0, 0, 0, flags, 0, 0, 0, 0]; // version, flags, locale
    data.extend_from_slice(bytes);
    make_box(kind, &make_box(b"data", &data))
}

fn jpeg_or_png(bytes: &[u8]) -> Option<u8> {
    if bytes.len() > 16 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(13)
    } else if bytes.len() > 16 && bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some(14)
    } else {
        None
    }
}

/// The `meta` box: a handler saying "this is iTunes-style metadata" and the item list.
fn meta_box(tags: &Tags) -> Result<Vec<u8>, String> {
    let mut ilst = Vec::new();
    for (kind, text) in [
        (&[0xA9, b'n', b'a', b'm'], tags.title),
        (&[0xA9, b'A', b'R', b'T'], tags.artist),
        (&[0xA9, b'a', b'l', b'b'], tags.album),
    ] {
        if !text.trim().is_empty() {
            ilst.extend(item(kind, 1, text.trim().as_bytes()));
        }
    }
    if !tags.artist.trim().is_empty() {
        ilst.extend(item(b"aART", 1, tags.artist.trim().as_bytes()));
    }
    if let Some(cover) = tags.cover {
        let flags = jpeg_or_png(cover).ok_or("the cover is neither a JPEG nor a PNG")?;
        if cover.len() > MAX_COVER_BYTES {
            return Err("the cover is too big".into());
        }
        ilst.extend(item(b"covr", flags, cover));
    }
    if ilst.is_empty() {
        return Err("nothing to write".into());
    }
    let mut hdlr = vec![0u8; 8]; // version/flags, pre_defined
    hdlr.extend_from_slice(b"mdir");
    hdlr.extend_from_slice(b"appl");
    hdlr.extend_from_slice(&[0u8; 8]);
    hdlr.push(0); // empty name
    let mut meta = vec![0u8; 4]; // version/flags
    meta.extend(make_box(b"hdlr", &hdlr));
    meta.extend(make_box(b"ilst", &ilst));
    Ok(make_box(b"meta", &meta))
}

/// Shift every chunk offset in the `trak` boxes of `moov` (a copy being rebuilt) by `delta`.
fn shift_offsets(moov: &mut [u8], delta: i64) -> Result<(), String> {
    fn walk(buf: &mut [u8], from: usize, to: usize, delta: i64) -> Result<(), String> {
        for b in boxes(buf, from, to)? {
            let (p, e) = b.payload();
            match &b.kind {
                b"trak" | b"mdia" | b"minf" | b"stbl" => walk(buf, p, e, delta)?,
                b"stco" => {
                    if e - p < 8 {
                        return Err("a stco box is cut short".into());
                    }
                    let n = u32::from_be_bytes(buf[p + 4..p + 8].try_into().unwrap()) as usize;
                    if n.checked_mul(4).map_or(true, |len| 8 + len > e - p) {
                        return Err("a stco box is cut short".into());
                    }
                    for i in 0..n {
                        let at = p + 8 + i * 4;
                        let old =
                            i64::from(u32::from_be_bytes(buf[at..at + 4].try_into().unwrap()));
                        let new =
                            u32::try_from(old + delta).map_err(|_| "a chunk offset doesn't fit")?;
                        buf[at..at + 4].copy_from_slice(&new.to_be_bytes());
                    }
                }
                b"co64" => {
                    if e - p < 8 {
                        return Err("a co64 box is cut short".into());
                    }
                    let n = u32::from_be_bytes(buf[p + 4..p + 8].try_into().unwrap()) as usize;
                    if n.checked_mul(8).map_or(true, |len| 8 + len > e - p) {
                        return Err("a co64 box is cut short".into());
                    }
                    for i in 0..n {
                        let at = p + 8 + i * 8;
                        let old = u64::from_be_bytes(buf[at..at + 8].try_into().unwrap());
                        let new = u64::try_from(old as i128 + i128::from(delta))
                            .map_err(|_| "a chunk offset doesn't fit")?;
                        buf[at..at + 8].copy_from_slice(&new.to_be_bytes());
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    walk(moov, 8, moov.len(), delta)
}

/// Fragments with absolute offsets or a trailing index would break when `moov` grows.
fn check_fragments(data: &[u8], top: &[Bx]) -> Result<(), String> {
    if top.iter().any(|b| &b.kind == b"mfra") {
        return Err("the file has a fragment index (mfra); not touched".into());
    }
    for moof in top.iter().filter(|b| &b.kind == b"moof") {
        let (p, e) = moof.payload();
        for traf in boxes(data, p, e)?
            .into_iter()
            .filter(|b| &b.kind == b"traf")
        {
            let (tp, te) = traf.payload();
            for tfhd in boxes(data, tp, te)?
                .into_iter()
                .filter(|b| &b.kind == b"tfhd")
            {
                let (fp, fe) = tfhd.payload();
                if fe - fp >= 4 && u32::from_be_bytes(data[fp..fp + 4].try_into().unwrap()) & 1 != 0
                {
                    return Err("the file's fragments use absolute offsets; not touched".into());
                }
            }
        }
    }
    Ok(())
}

/// The file with `tags` written into it. Any `meta` already there is replaced; other metadata stays.
pub fn tag_bytes(file: &[u8], tags: &Tags) -> Result<Vec<u8>, String> {
    let top = boxes(file, 0, file.len())?;
    if top.first().map(|b| b.kind) != Some(*b"ftyp") {
        return Err("not an MP4/m4a file".into());
    }
    let mut moovs = top.iter().filter(|b| &b.kind == b"moov");
    let (Some(moov), None) = (moovs.next(), moovs.next()) else {
        return Err("the file has no (or two) moov boxes".into());
    };
    check_fragments(file, &top)?;

    let meta = meta_box(tags)?;
    let (mp, me) = moov.payload();
    let mut payload: Vec<u8> = Vec::with_capacity(me - mp + meta.len() + 16);
    let mut placed = false;
    for child in boxes(file, mp, me)? {
        if &child.kind == b"udta" {
            // Keep whatever else lives in udta, swap its meta for ours.
            let (up, ue) = child.payload();
            let mut inner: Vec<u8> = Vec::new();
            for c in boxes(file, up, ue)? {
                if &c.kind != b"meta" {
                    inner.extend_from_slice(&file[c.start..c.end]);
                }
            }
            inner.extend_from_slice(&meta);
            payload.extend(make_box(b"udta", &inner));
            placed = true;
        } else {
            payload.extend_from_slice(&file[child.start..child.end]);
        }
    }
    if !placed {
        payload.extend(make_box(b"udta", &meta));
    }
    let mut new_moov = make_box(b"moov", &payload);

    // Everything after moov moves by this much; audio that comes after it needs its offsets shifted.
    let delta = new_moov.len() as i64 - (moov.end - moov.start) as i64;
    let audio_after = top
        .iter()
        .any(|b| &b.kind == b"mdat" && b.start > moov.start);
    if audio_after && delta != 0 {
        shift_offsets(&mut new_moov, delta)?;
    }

    let mut out = Vec::with_capacity(file.len() + delta.max(0) as usize);
    out.extend_from_slice(&file[..moov.start]);
    out.extend_from_slice(&new_moov);
    out.extend_from_slice(&file[moov.end..]);

    // Never hand back something that doesn't read as a well-formed file.
    let again = boxes(&out, 0, out.len())?;
    if again.len() != top.len() {
        return Err("the result didn't check out".into());
    }
    Ok(out)
}

/// Tag the file in place: write a copy next to it, check it, then replace the original. On any
/// problem the original is left as it was.
pub fn write_file(path: &Path, tags: &Tags) -> Result<(), String> {
    let meta = fs::metadata(path).map_err(|e| format!("can't read {}: {e}", path.display()))?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return Err("not a normal file, or too big".into());
    }
    let bytes = fs::read(path).map_err(|e| format!("can't read {}: {e}", path.display()))?;
    let tagged = tag_bytes(&bytes, tags)?;
    // `.tagging` is not an audio extension, so nothing mistakes the copy for a song.
    let tmp = path.with_extension("tagging");
    fs::write(&tmp, &tagged).map_err(|e| format!("can't write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("can't replace {}: {e}", path.display())
    })
}

/// The picture inside a `data:image/...;base64,...` URL (what the island gets from the player), if it
/// is a JPEG or PNG of a sensible size.
pub fn cover_from_data_url(url: &str) -> Option<Vec<u8>> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let (head, body) = url.strip_prefix("data:")?.split_once(',')?;
    if !head.ends_with(";base64") || body.len() > MAX_COVER_BYTES * 2 {
        return None;
    }
    let bytes = STANDARD.decode(body).ok()?;
    (bytes.len() <= MAX_COVER_BYTES && jpeg_or_png(&bytes).is_some()).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg() -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0];
        v.extend(std::iter::repeat(7u8).take(40));
        v
    }

    fn tags<'a>() -> Tags<'a> {
        Tags {
            title: "Hey Jude",
            artist: "The Beatles",
            album: "Past Masters",
            cover: None,
        }
    }

    /// ftyp + moov(trak/mdia/minf/stbl/stco -> the audio) + mdat, or with mdat first. `extra` goes in moov.
    fn mp4(moov_first: bool, extra: &[u8]) -> Vec<u8> {
        let ftyp = make_box(b"ftyp", b"M4A \0\0\0\0M4A isom");
        let audio = b"AUDIO-AUDIO-AUDIO";
        let mdat = make_box(b"mdat", audio);
        let build_moov = |offset: u32| {
            let mut stco = vec![0, 0, 0, 0, 0, 0, 0, 2]; // version/flags, two entries
            stco.extend_from_slice(&offset.to_be_bytes());
            stco.extend_from_slice(&(offset + 5).to_be_bytes());
            let stbl = make_box(b"stbl", &make_box(b"stco", &stco));
            let trak = make_box(b"trak", &make_box(b"mdia", &make_box(b"minf", &stbl)));
            let mut payload = make_box(b"mvhd", &[0u8; 100]);
            payload.extend(trak);
            payload.extend_from_slice(extra);
            make_box(b"moov", &payload)
        };
        let moov_len = build_moov(0).len();
        let mut f = ftyp.clone();
        if moov_first {
            let audio_at = (ftyp.len() + moov_len + 8) as u32; // after the mdat header
            f.extend(build_moov(audio_at));
            f.extend(mdat);
        } else {
            let audio_at = (ftyp.len() + 8) as u32;
            f.extend(mdat);
            f.extend(build_moov(audio_at));
        }
        f
    }

    fn find<'a>(data: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
        let (mut from, mut to) = (0, data.len());
        let mut found = None;
        for kind in path {
            let b = boxes(data, from, to)
                .ok()?
                .into_iter()
                .find(|b| &b.kind == *kind)?;
            let (p, e) = b.payload();
            found = Some(&data[p..e]);
            from = p;
            to = e;
            if &b.kind == b"meta" {
                from += 4; // meta is a "full" box: version and flags come first
            }
        }
        found
    }

    fn text_of(data: &[u8], kind: &[u8; 4]) -> Option<String> {
        let ilst = find(data, &[b"moov", b"udta", b"meta", b"ilst"])?;
        let item = boxes(ilst, 0, ilst.len())
            .ok()?
            .into_iter()
            .find(|b| &b.kind == kind)?;
        let (p, e) = item.payload();
        let d = boxes(ilst, p, e)
            .ok()?
            .into_iter()
            .find(|b| &b.kind == b"data")?;
        let (dp, de) = d.payload();
        Some(String::from_utf8_lossy(&ilst[dp + 8..de]).into_owned())
    }

    fn stco(data: &[u8]) -> Vec<u32> {
        let p = find(
            data,
            &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stco"],
        )
        .unwrap();
        (0..2)
            .map(|i| u32::from_be_bytes(p[8 + i * 4..12 + i * 4].try_into().unwrap()))
            .collect()
    }

    #[test]
    fn tags_are_written_and_the_audio_offsets_follow_when_moov_comes_first() {
        let f = mp4(true, &[]);
        let out = tag_bytes(&f, &tags()).unwrap();
        assert!(out.len() > f.len());
        assert_eq!(
            text_of(&out, &[0xA9, b'n', b'a', b'm']).as_deref(),
            Some("Hey Jude")
        );
        assert_eq!(
            text_of(&out, &[0xA9, b'A', b'R', b'T']).as_deref(),
            Some("The Beatles")
        );
        assert_eq!(
            text_of(&out, &[0xA9, b'a', b'l', b'b']).as_deref(),
            Some("Past Masters")
        );
        assert_eq!(text_of(&out, b"aART").as_deref(), Some("The Beatles"));
        // each chunk offset still points at the audio
        let offs = stco(&out);
        assert_eq!(&out[offs[0] as usize..offs[0] as usize + 5], b"AUDIO");
        assert_eq!(offs[1], offs[0] + 5);
        // and the audio bytes themselves are unchanged
        assert!(out.ends_with(&make_box(b"mdat", b"AUDIO-AUDIO-AUDIO")));
    }

    #[test]
    fn nothing_shifts_when_the_audio_comes_before_moov() {
        let f = mp4(false, &[]);
        let before = stco(&f);
        let out = tag_bytes(&f, &tags()).unwrap();
        assert_eq!(stco(&out), before);
        assert_eq!(&out[before[0] as usize..before[0] as usize + 5], b"AUDIO");
        assert_eq!(
            text_of(&out, &[0xA9, b'n', b'a', b'm']).as_deref(),
            Some("Hey Jude")
        );
    }

    #[test]
    fn tagging_again_replaces_the_tags_and_keeps_other_metadata() {
        let other = make_box(b"udta", &make_box(b"xyz1", b"keep me"));
        let f = mp4(true, &other);
        let once = tag_bytes(&f, &tags()).unwrap();
        assert_eq!(
            find(&once, &[b"moov", b"udta", b"xyz1"]),
            Some(&b"keep me"[..])
        );
        let twice = tag_bytes(
            &once,
            &Tags {
                title: "Other",
                artist: "X",
                album: "",
                cover: None,
            },
        )
        .unwrap();
        assert_eq!(
            text_of(&twice, &[0xA9, b'n', b'a', b'm']).as_deref(),
            Some("Other")
        );
        assert_eq!(
            text_of(&twice, &[0xA9, b'a', b'l', b'b']),
            None,
            "an empty album writes nothing"
        );
        assert_eq!(
            find(&twice, &[b"moov", b"udta", b"xyz1"]),
            Some(&b"keep me"[..])
        );
        let offs = stco(&twice);
        assert_eq!(&twice[offs[0] as usize..offs[0] as usize + 5], b"AUDIO");
        // tagging the same text twice gives the same file
        assert_eq!(tag_bytes(&once, &tags()).unwrap(), once);
    }

    #[test]
    fn a_cover_is_embedded_as_jpeg_or_png_and_anything_else_is_refused() {
        let f = mp4(true, &[]);
        let j = jpeg();
        let out = tag_bytes(
            &f,
            &Tags {
                cover: Some(&j),
                ..tags()
            },
        )
        .unwrap();
        let ilst = find(&out, &[b"moov", b"udta", b"meta", b"ilst"]).unwrap();
        let covr = boxes(ilst, 0, ilst.len())
            .unwrap()
            .into_iter()
            .find(|b| &b.kind == b"covr")
            .unwrap();
        let (p, e) = covr.payload();
        let data = boxes(ilst, p, e).unwrap()[0];
        let (dp, de) = data.payload();
        assert_eq!(ilst[dp + 3], 13, "JPEG flag");
        assert_eq!(&ilst[dp + 8..de], &j[..]);
        let bad = Tags {
            cover: Some(b"<html>not an image at all</html>"),
            ..tags()
        };
        assert!(tag_bytes(&f, &bad).is_err());
    }

    #[test]
    fn files_it_cannot_be_sure_about_are_refused_untouched() {
        assert!(tag_bytes(b"ID3\x03\0\0\0\0\0\0 just an mp3", &tags()).is_err());
        let mut cut = mp4(true, &[]);
        cut.truncate(cut.len() - 3);
        assert!(tag_bytes(&cut, &tags()).is_err(), "a cut-short box");
        let mut with_index = mp4(true, &[]);
        with_index.extend(make_box(b"mfra", b"xxxx"));
        assert!(tag_bytes(&with_index, &tags())
            .unwrap_err()
            .contains("mfra"));
        // a fragment whose tfhd has an absolute base offset
        let tfhd = make_box(b"tfhd", &[0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
        let mut frag = mp4(true, &[]);
        frag.extend(make_box(b"moof", &make_box(b"traf", &tfhd)));
        assert!(tag_bytes(&frag, &tags()).unwrap_err().contains("absolute"));
        // a relative one is fine
        let tfhd = make_box(b"tfhd", &[0, 2, 0, 0, 0, 0, 0, 1]);
        let mut frag = mp4(true, &[]);
        frag.extend(make_box(b"moof", &make_box(b"traf", &tfhd)));
        assert!(tag_bytes(&frag, &tags()).is_ok());
        assert!(tag_bytes(
            &mp4(true, &[]),
            &Tags {
                title: " ",
                artist: "",
                album: "",
                cover: None
            }
        )
        .is_err());
    }

    #[test]
    fn write_file_replaces_the_file_and_leaves_no_copy_behind() {
        let dir = std::env::temp_dir().join(format!("lemma-tags-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("The Beatles - Hey Jude.m4a");
        let original = mp4(true, &[]);
        fs::write(&path, &original).unwrap();
        write_file(&path, &tags()).unwrap();
        let now = fs::read(&path).unwrap();
        assert_ne!(now, original);
        assert_eq!(
            text_of(&now, &[0xA9, b'n', b'a', b'm']).as_deref(),
            Some("Hey Jude")
        );
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            1,
            "no .tagging file is left"
        );

        // a file that isn't an m4a is left exactly as it was
        let mp3 = dir.join("x.mp3");
        fs::write(&mp3, b"not an mp4").unwrap();
        assert!(write_file(&mp3, &tags()).is_err());
        assert_eq!(fs::read(&mp3).unwrap(), b"not an mp4");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        assert!(write_file(&dir.join("gone.m4a"), &tags()).is_err());
    }

    #[test]
    fn covers_come_out_of_data_urls() {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let url = format!("data:image/jpeg;base64,{}", STANDARD.encode(jpeg()));
        assert_eq!(cover_from_data_url(&url), Some(jpeg()));
        assert_eq!(cover_from_data_url("data:image/svg+xml;utf8,<svg/>"), None);
        assert_eq!(
            cover_from_data_url(&format!(
                "data:text/plain;base64,{}",
                STANDARD.encode("hello hello hello hello")
            )),
            None
        );
        assert_eq!(cover_from_data_url("https://example.com/a.jpg"), None);
        assert_eq!(cover_from_data_url("data:image/png;base64,!!!"), None);
    }
}
