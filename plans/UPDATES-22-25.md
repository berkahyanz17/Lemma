# Lemma plans: Updates 22 to 25

Status: plan only, nothing built. Written from the README, `CLAUDE.md` and `final.md`; the source was not read, so file and function names for NEW work are assumptions to check. Each update needs the owner's `GO`. Two features per update, no new crates.

## Rules that apply to all of them
- Idle cost stays near zero. Stop all loops when the island hides. Animate transform and opacity only. Respect reduced motion.
- Any failure falls back to today's behaviour.
- New settings go in `config.json`, applied live from the tray.
- Bump `VERSION` each update (0.22, 0.23, ...). Update README and `CLAUDE.md`.
- Never overwrite a user's file (`create_new`). Never commit an API key (the repo is public).

## Update 22: Accuracy (VERSION 0.22) - DELIVERED, see CLAUDE.md

Problem: Lemma matches by text, so bad tags or look-alike titles give wrong lyrics/covers, and the wrong result is then stored.

**(a) Stricter matching + Fix this song**
- Lyrics: tighten the length check (README: within 3 s), require the artist to fit, prefer album-aware hits.
- Cover: reject hits where artist or album does not fit; prefer album-aware hits.
- Ctrl+Alt+R already retries lyrics and cover together. New: a **Fix this song** pick panel (like the VLC/Library setup forms) showing the current guess and a search box with candidates. The pick is saved in Lemmabase and wins over automatic matches, also after a restart. Tray row in "Lyrics and covers".

**(b) Tags in downloaded m4a**
- After yt-dlp finishes, write title, artist, album, year and cover into the file with a small hand-written MP4 writer (`moov/udta/meta/ilst` atoms), std only.
- Data from the player metadata and the cover Lemma already fetched.
- Stays m4a. No conversion to mp3 (renaming is not conversion and breaks players; real conversion needs an encoder).
- Caveat: yt-dlp may fetch a different edit than the one playing.
- Verify with a mock file in the scratch crate, never overwrite an existing tagged file.

## Update 23: Layouts (VERSION 0.23) - DELIVERED, see CLAUDE.md

**(a) Multi-pill canvas + Queue island**
- Canvas is fixed 480x270 in `shell/overlay.rs` (`CANVAS_W/H`) and `src/lib/layout.ts`; change both together. Click-through today uses one rect (`set_hit_rect`); needs one rect per pill, updated while pills move.
- Queue island: next VLC tracks (reuse `up_next` / `batch::upcoming`). VLC only, hidden for other sources even when on.
- Tray > Appearance > **Queue island** (`"queueIsland"`, default on). **Ctrl+Alt+I** toggles it.

**(b) Layouts and arrangement**
- **Ctrl+Alt+A** cycles Centre, Left, Right, Row, Staggered V (main high centre, others lower at the sides), Fan (main on top, others angled behind like cards). With fewer than 3 pills, staggered/fan fall back to Row.
- **Ctrl+Alt+N**: 1 visible pill cycles through pills; 3 pills swap the centre with a side, alternating left/right, so all 6 orders appear once (e.g. M Q S, Q M S, Q S M, S Q M, S M Q, M S Q); more than 3 rotate one slot and wrap.
- The centre slot is always the big pill.
- Animation: existing Motion springs. Pills swap on arcs; the one moving to the centre passes in front (scale about 1.06), the other behind (about 0.94, dimmer); roughly 350 ms, second pill about 40 ms later.

## Update 24: Identify (VERSION 0.24) - DELIVERED, see CLAUDE.md

There is no local-only way to identify arbitrary songs (that needs a reference database), so this uses an online service.

**(a) Identify island**
- Lemma-logo pill: tap = single identify (about 10 s), long press = auto mode with a visible AUTO mark (never listens silently).
- Capture: on-demand WASAPI loopback (start, record, stop). Today capture runs only while the island is visible and playing.
- (Replaced in Update 27: AudD removed, AcoustID instead.) Service was: **AudD** through `ureq` (token + upload). ACRCloud needs HMAC-SHA1, which Lemma has no code for. Check AudD's current free-tier terms first.
- Token: each user pastes their own in tray > "Identify setup..." (like the VLC password form), stored in `config.json`. No token: pill says "Set up key".
- Reachable while hidden: tray item **Identify song** at top level. It wakes the island into a listening state, shows the result, then hides. In fullscreen apps, show the result as a tray notification.
- No hotkey for identify itself (deliberate, hotkey sprawl). Tray > Appearance > **Identify island** (`"identifyIsland"`, default on). **Ctrl+Alt+I** now cycles: both on, identify only, queue only, both off.
- Privacy: audio leaves the PC, so say so in the README.
- Animation: idle still logo (zero cost); tap = press-in then three soft rings every about 1.6 s following one loudness value; thin progress arc over the window; long press fills a ring in about 0.5 s then locks into slow pulse; matched = rings collapse, logo morphs into cover, title and artist slide in; no match = 250 ms shake, "No match", idle after 2 s.

**(b) Download confirm**
- After a match: "Download?" with two small buttons, self-dismiss after about 8 s. Reuses the yt-dlp path and the Update 22 tags.

## Update 25: Extras (VERSION 0.25) - (a) DELIVERED, (b) DELIVERED in Update 26

**(a) Secondary media pills:** one pill per extra playing media session. `media/gsmtc.rs` follows one session today and needs to list all.

**(b) Local fingerprinting (PARKED):** Chromaprint locally, send only the fingerprint to AcoustID, cache the MusicBrainz result forever in Lemmabase, use it for exact lyrics/cover lookups. Needs the owner to approve crates (Symphonia, a Chromaprint port) or a hand-written fingerprinter. Do not start without that decision.

## Open decisions
- AudD vs another service (check free tier).
- Exact look of Staggered V and Fan.
- Whether the centre slot is always the big pill (assumed yes).
