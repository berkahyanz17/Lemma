# Island

A dynamic-island style media overlay for Windows. Tauri 2 (Rust) + React + TypeScript + Motion.

It follows whatever app Windows treats as the active media session (Spotify, browsers, Windows
Media Player, ...) plus VLC through its web interface (VLC 3.x doesn't publish to Windows' media
controls), and shows it in a pill pinned to the top centre of the primary monitor.

## States

| State | When |
|---|---|
| compact | something is playing: cover + equaliser |
| peek | new track, or play/pause flipped: cover + title + artist for ~3.4 s |
| expanded | cursor over the pill: cover, title, artist, seek bar, prev / play-pause / next; taller with three lyric lines when lyrics are available |
| hidden | nothing playing, or paused for 6+ s (hover the top edge to bring it back) |

Two small buttons sit beside the playback controls in the expanded view:
- **Pin** (left): keeps the island open (expanded) instead of collapsing when the cursor leaves. It still hides when nothing is playing or a fullscreen app is running.
- **Lyrics** (right, only on tracks that have lyrics): shows or hides the lyric lines, including the line in the peek.

Both are remembered between runs (WebView `localStorage`).
Mouse wheel in the expanded view: over the **progress bar** it seeks (5 s per notch, up = forward);
anywhere else on the island it changes the **system volume** (the same as your keyboard's volume keys, so Windows shows its usual volume popup).

A small **×** at the top right quits Island: the first click turns it into "Quit?", a second click within 3 s quits.

The accent colour (equaliser, progress bar, active buttons) follows the cover: its dominant saturated colour, lightened to read on black. Colourless covers (greys, black and white) keep white.

The overlay is click-through everywhere except over the pill, never takes focus, stays out of
Alt-Tab and the taskbar, and hides itself while a fullscreen app or game is running.
Tray icon: show/hide, lyrics and cover fetching on/off, lyrics timing, monitor, position, start with Windows, open logs folder, quit.

## Prerequisites (Windows)

- Node.js 20+
- Rust (stable, MSVC toolchain) and the "Desktop development with C++" workload from Visual Studio Build Tools
- WebView2 runtime (already on Windows 11 and up-to-date Windows 10)

## Run

```powershell
npm install
npm run tauri dev       # dev build with hot reload
npm run tauri build     # installer in src-tauri/target/release/bundle/nsis
```

`npm run dev` alone opens the UI in a normal browser with a fake track, which is handy for
tweaking the animation without compiling Rust.

## Install as a normal app

`npm run tauri build` produces an installer at `src-tauri/target/release/bundle/nsis/Island_0.1.0_x64-setup.exe`
(per-user install, no admin rights; it appears in Apps & features and can be uninstalled normally).
The bare `island.exe` next to it also works on its own.

No Rust toolchain on the machine? Push the project to GitHub and run **Actions > Build installer**
(`.github/workflows/build.yml`); the installer is attached to the run as an artifact.

Once installed:
- Only one Island runs at a time; launching it again does nothing.
- Tray icon > **Start with Windows** adds or removes it from your login items (`HKCU\...\Run`, no admin needed).
- Lyrics, covers, logs and config live in `%APPDATA%\island`, so they survive updates and uninstalls.
- The installer isn't code-signed, so Windows SmartScreen shows "unknown publisher" once: More info > Run anyway.
- Replace the placeholder icons with `npx tauri icon your-logo.png` before you build, if you care about the look.

## VLC setup

1. VLC > Tools > Preferences > Show settings: All > Interface > Main interfaces: tick **Web**.
2. Same tree, Main interfaces > **Lua** > Lua HTTP > set a **Password**. Restart VLC.
3. Put the same password in `%APPDATA%\island\config.json` (Island writes a template there on first run):

   ```json
   { "vlcPort": 8080, "vlcPassword": "your-password" }
   ```

   `ISLAND_VLC_PASSWORD` in the environment overrides the file. Restart Island after editing.

Which source wins: the Windows media session wins ties. VLC takes over when it is playing and the
system session isn't (or the system has nothing). Island polls `127.0.0.1` only; if VLC isn't
running or the password is wrong, VLC is silently skipped.

## Lyrics

Synced lyrics come from [LRCLIB](https://lrclib.net) (free, no key). For each new track Island looks for:

1. a `.lrc` next to the music file (VLC only, the only source that gives a file path),
2. a cached copy in `%APPDATA%\island\lyrics`,
3. otherwise it downloads from LRCLIB and saves `Song.lrc` **next to the music file**. If it can't write
   there (read-only folder, network drive) it saves to the cache folder instead.

An existing `.lrc` is never overwritten, so you can fix or replace one by hand. Long current lines wrap onto a second line (ellipsis beyond two). Lines show in the peek view
(under the title) and in the expanded view (previous / current / next).

Notes:
- Tags are often wrong (YouTube rips put the channel in the artist tag and the video title in the title and
  album tags), so each song is tried as several readings, best first: the tags, the file name, and the title
  tag on its own (it usually holds "Artist - Title"). Tags whose artist looks like a channel
  ("... lyric", "... lirik", "official") are tried last. Upload junk like `(Official Lyric Video)`,
  `(320 kbps)`, `| Lirik Lagu` and a trailing `Lyrics` is stripped first, and a free-text search handles both
  `Artist - Title` and `Title - Artist`. A hit must be within 3 s of the track's length, so a bare title like
  `Best Part.mp3` can't pick up a different song with the same name. YouTube videos in a browser rarely match.
- **Nothing showing? Read `%APPDATA%\island\lyrics.log`.** Every track gets a few lines: what it was looked up
  as, each request and its result, and the reason for a miss (`not found`, or `NETWORK/SERVER ERROR: ...`).
  No log file at all means the old build is still running.
- Only synced lyrics are used; if LRCLIB only has plain text, nothing is shown.
- Optional keys in `%APPDATA%\island\config.json`: `"lyrics": false` turns the feature (and all lookups) off;
  `"lyricsOffsetMs": 500` delays the lyrics by 500 ms (negative shows them earlier). The tray menu changes these live
  and saves them here (your VLC keys are left alone), so editing the file by hand is only needed while Island is closed.
- A song LRCLIB doesn't have is asked about once per run, not on every poll.

## Layout

```
src/                     React UI
  Island.tsx             state machine + morphing pill (Motion springs)
  useSettings.ts         live settings from the tray
  accent.ts / useAccent.ts  accent colour from the cover (canvas, 24x24 sample)
  parts.tsx              cover art, equaliser, progress bar, controls
  layout.ts              pill sizes per state, hit-test rect  <- tweak sizes here
  useMedia.ts            subscribes to the native media state
  useCover.ts            web cover for the current track when the player has none
  useLyrics.ts           lyrics for the current track + which line is current (timer-based, no per-frame polling)
  bridge.ts              invoke/listen wrappers (no-ops outside Tauri)
src-tauri/src/
  gsmtc.rs               Windows media session reader + playback commands (WinRT)
  win32.rs               overlay window styles, fullscreen detection
  vlc.rs                 VLC source over its HTTP interface (std-only client, has tests)
  lrc.rs                 LRC parser, LRCLIB client (ureq), save-beside-file / cache logic (has tests)
  cover.rs               cover art lookup: iTunes, MusicBrainz/CAA, save-beside-file / cache (has tests)
  coverwork.rs           cover worker thread, mirrors lyrics.rs
  lyrics.rs              lyrics worker thread: lookups off the media thread, pushes results to the UI
  settings.rs            live settings in config.json (tray changes are saved without touching other keys; has tests)
  paths.rs               %APPDATA%\island
  startup.rs             single-instance lock, start-with-Windows (Run key)
  crash.rs               panic hook + UI error sink -> %APPDATA%\island\crash.log
  media.rs               media thread: poll both sources, emit on change, Tauri commands
  overlay.rs             placement, click-through hit testing, tray
  model.rs               shared state/command types
  demo.rs                fake media source for non-Windows builds
```

## How it fits together

- `media.rs` polls the media session every 400 ms on its own thread and emits `media://state` only
  when the track, play state or cover changes, or the position jumps (a seek). Between events the UI
  extrapolates the progress bar itself.
- The window is a fixed transparent 480x270 canvas. `overlay.rs` tracks the cursor and toggles
  click-through depending on whether it is inside the pill's rectangle (reported by the UI via
  `set_hit_rect`), and sends `island://over` so the UI knows when to expand.
- The cursor check reads the cursor and window rectangle straight from Win32 and ticks every 16 ms only
  when the cursor is within ~120 px of the pill (60 ms otherwise, 250 ms when there is no media), so the
  idle cost is near zero. VLC is skipped for 2 s after any failed request instead of being retried every poll.
- If you change the canvas size, change it in both `overlay.rs` (`CANVAS_W/H`) and `src/layout.ts`.

## Monitor and position

Tray > **Monitor** cycles through your displays (the choice is remembered by display name; if it is unplugged the island
goes back to the primary one). Tray > **Position** cycles Centre / Left / Right (the widest view keeps a 16 px gap to the
screen edge). Saved as `"monitor"` and `"align"` in `config.json`.

## Cover art

When the player gives no cover (typical for local files in VLC), Island fetches one, the same way as lyrics:

1. an image next to the music file with the same name: `Song.jpg`, `.jpeg` or `.png`,
2. a cached copy in `%APPDATA%\island\covers`,
3. the web: the [iTunes Search API](https://performance-partners.apple.com/search-api) (no key), then
   [MusicBrainz](https://musicbrainz.org/doc/MusicBrainz_API) + [Cover Art Archive](https://wiki.musicbrainz.org/Cover_Art_Archive/API).
   A hit is saved as `Song.jpg` **next to the music file** (cache folder if that isn't writable). Existing images are never overwritten.

Notes:
- A cover the player provides (embedded art, Spotify, browsers) always wins; the web is only asked when there is none.
- Songs are matched by title plus artist or length, so a cover version or a same-titled song doesn't get the wrong picture.
  Uses the same readings as lyrics (tags, file name, title tag).
- Folder images like `Folder.jpg` / `AlbumArtSmall.jpg` (Windows Media Player leftovers) are ignored on purpose.
- Requests are throttled to the services' published limits (iTunes ~20/min, MusicBrainz 1/s), so a long skip-through
  fills in covers gradually.
- Deezer isn't used: its developer FAQ says images may not be stored. Apple's and MusicBrainz's terms are also yours to
  check if you care; this is meant for personal use on your own library.
- Log: `%APPDATA%\island\covers.log`. Tray > **Fetch cover art** (or `"covers": false` in `config.json`) turns it off.

## Crashes

- If the island vanishes or misbehaves, look at `%APPDATA%\island\crash.log`. Rust panics (any thread) and UI render errors land there.
- The UI is wrapped in an error boundary and remounts itself ~1.5 s after a render error; a panic inside a lyrics lookup is caught and the worker carries on. Release builds no longer abort on panic.

## Notes

- Cover art is sent to the UI as a base64 data URL with every state event, including seeks.
- The equaliser is decorative. A real one needs WASAPI loopback capture on the Rust side.
- Icons in `src-tauri/icons` are placeholders; replace them with `npx tauri icon your-logo.png`.
- Controls depend on what the source app supports (some browsers ignore seek or previous).
