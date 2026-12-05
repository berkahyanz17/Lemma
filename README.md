# Lemma

A dynamic-island style media overlay for Windows. Tauri 2 (Rust) + React + TypeScript + Motion.

> Lemma was called Island before. On first start it moves your old `%APPDATA%\island` folder (settings, VLC
> password, lyrics and cover caches) to `%APPDATA%\lemma`, and an "Island" start-with-Windows entry is replaced by
> a "Lemma" one. Uninstall the old Island first. `ISLAND_VLC_PASSWORD` still works next to `LEMMA_VLC_PASSWORD`.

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

A small **×** at the top right quits Lemma: the first click turns it into "Quit?", a second click within 3 s quits.

The accent colour (equaliser, progress bar, active buttons) follows the cover: its dominant saturated colour, lightened to read on black. Colourless covers (greys, black and white) keep white.

The overlay is click-through everywhere except over the pill, never takes focus, stays out of
Alt-Tab and the taskbar, and hides itself while a fullscreen app or game is running.
Tray icon: show/hide, lyrics and cover fetching on/off, live equaliser, lyrics timing, lyrics and covers (retry, download the whole VLC playlist), monitor, position, library folder, VLC setup, start with Windows, check for updates, open logs folder, quit.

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

`npm run tauri build` produces an installer at `src-tauri/target/release/bundle/nsis/Lemma_0.1.0_x64-setup.exe`
(per-user install, no admin rights; it appears in Apps & features and can be uninstalled normally).
The bare `lemma.exe` next to it also works on its own.

No Rust toolchain on the machine? Push the project to GitHub and run **Actions > Build installer**
(`.github/workflows/build.yml`); the installer is attached to the run as an artifact.

Once installed:
- Only one Lemma runs at a time; launching it again does nothing.
- Tray icon > **Start with Windows** adds or removes it from your login items (`HKCU\...\Run`, no admin needed).
- Config, logs and caches live in `%APPDATA%\lemma`, and your library (lyrics and covers) in the Lemmabase folder you choose on first launch, so both survive updates and uninstalls.
- The installer isn't code-signed, so Windows SmartScreen shows "unknown publisher" once: More info > Run anyway.
- Replace the placeholder icons with `npx tauri icon your-logo.png` before you build, if you care about the look.

## Updates

Lemma can check GitHub for a newer version and install it. One-time setup:
1. Push the project to a GitHub repo (private repos won't work for the check).
2. Put the repo in `%APPDATA%\lemma\config.json`: `"updateRepo": "your-name/lemma"`, restart Lemma.
3. To release: bump nothing by hand, just push a tag: `git tag v0.2.0 && git push --tags`. The workflow builds the
   installer with that version and publishes a GitHub Release with it attached.

Then, 45 seconds after start and every 12 hours, Lemma asks GitHub for the latest release. If it is newer than the
running version, the tray item **Check for updates** turns into **Update to v0.2.0 (click to install)**; clicking it
downloads the installer to your temp folder, starts it and quits Lemma so it can be replaced. The installer is
only ever downloaded from `github.com/<updateRepo>/releases/download/...`. Clicking **Check for updates** when nothing
is pending checks right away and tells you the result in the tray tooltip. Details go to `%APPDATA%\lemma\update.log`.
There are no signing keys involved, so the trust is GitHub's HTTPS plus your own repo; releases from a repo you don't
control would be trusted just the same, so only point `updateRepo` at your own.

## VLC setup

1. VLC > Tools > Preferences > Show settings: All > Interface > Main interfaces: tick **Web**.
2. Same tree, Main interfaces > **Lua** > Lua HTTP > set a **Password**. Restart VLC.
3. Tell Lemma the password: tray icon > **VLC setup...**, type the password (and the port if you changed it from
   8080) and press Save. It is stored in `%APPDATA%\lemma\config.json` and used at once, no restart needed.
   If VLC is running but rejects the password, Lemma also pops up a "VLC needs its password" hint (click it to
   open the same form), and the player chip in the expanded view reads "VLC password?".

   You can still edit the file by hand while Lemma is closed:

   ```json
   { "vlcPort": 8080, "vlcPassword": "your-password" }
   ```

   `LEMMA_VLC_PASSWORD` in the environment overrides the file (and so the form).

Which source wins: the Windows media session wins ties. VLC takes over when it is playing and the
system session isn't (or the system has nothing). When both are available, the expanded view shows a small
player chip (e.g. `VLC ⇄`): click it to show the other player. Your choice holds for as long as that player is
still there; when it closes, the automatic rule applies again. Lemma polls `127.0.0.1` only; if VLC isn't
running, VLC is silently skipped. A wrong password is reported (hint above) but never blocks the other player.

## Lyrics

Synced lyrics come from [LRCLIB](https://lrclib.net) (free, no key). For each new track Lemma looks for:

1. the **library**, `<your folder>\Lemmabase\lyrics\Artist - Title.lrc` (see "Library folder" below),
2. a `.lrc` next to the music file (VLC only, the only source that gives a file path),
3. the old cache in `%APPDATA%\lemma\lyrics`,
4. otherwise it downloads from LRCLIB and saves it **in the library**. With no library folder chosen it saves
   `Song.lrc` next to the music file as before, and if it can't write there (read-only folder, network drive) the
   cache folder.

A lookup that fails because of the network or LRCLIB is retried while the song is still playing (after 5 s, 20 s, 60 s
and 3 min). While a VLC song plays, the next three songs in VLC's playlist are looked up in the background, so their
lyrics and covers are already stored when they start.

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
- **Nothing showing? Read `%APPDATA%\lemma\lyrics.log`.** Every track gets a few lines: what it was looked up
  as, each request and its result, and the reason for a miss (`not found`, or `NETWORK/SERVER ERROR: ...`).
  No log file at all means the old build is still running.
- Only synced lyrics are used; if LRCLIB only has plain text, nothing is shown.
- Optional keys in `%APPDATA%\lemma\config.json`: `"lyrics": false` turns the feature (and all lookups) off;
  `"lyricsOffsetMs": 500` delays the lyrics by 500 ms (negative shows them earlier). The tray menu changes these live
  and saves them here (your VLC keys are left alone), so editing the file by hand is only needed while Lemma is closed.
- A song LRCLIB doesn't have is asked about once per run, not on every poll.

## Layout

```
src/                     React UI
  Lemma.tsx             state machine + morphing pill (Motion springs)
  viz.ts                 shared listener for live equaliser levels
  useSettings.ts         live settings from the tray
  useVlcLink.ts, VlcSetup.tsx  VLC password hint and setup form
  accent.ts / useAccent.ts  accent colour from the cover (canvas, 24x24 sample)
  parts.tsx              cover art, equaliser, progress bar, controls
  layout.ts              pill sizes per state, hit-test rect  <- tweak sizes here
  useMedia.ts            subscribes to the native media state
  useCover.ts            web cover for the current track when the player has none
  useLyrics.ts           lyrics for the current track + which line is current (timer-based, no per-frame polling)
  bridge.ts              invoke/listen wrappers (no-ops outside Tauri)
src-tauri/src/
  gsmtc.rs               Windows media session reader + playback commands (WinRT)
  win32.rs               overlay window styles (and focus on/off for the setup form), fullscreen detection
  vlc.rs                 VLC source over its HTTP interface, incl. playlist listing (std-only client, has tests)
  lrc.rs                 LRC parser, LRCLIB client (ureq), save-beside-file / cache logic (has tests)
  cover.rs               cover art lookup: iTunes, MusicBrainz/CAA, save-beside-file / cache (has tests)
  coverwork.rs           cover worker thread, mirrors lyrics.rs
  lyrics.rs              lyrics worker thread: lookups off the media thread, pushes results to the UI
  batch.rs               playlist batch loop (progress, stop) and playlist -> queries (has tests)
  batchrun.rs            runs a batch in the background from the tray
  viz.rs                 audio -> equaliser bands: FFT, smoothing (pure, has tests)
  wasapi.rs              system audio capture (WASAPI loopback), runs only while needed
  vizrun.rs              capture thread + `viz://bands` events, `set_viz` from the UI
  updater.rs             GitHub Releases check, version compare, installer download (has tests)
  updaterun.rs           update check schedule + tray item
  kind.rs / download.rs  which items are streamed songs; when a download starts (pure, tested)
  ytdlp.rs / sha256.rs   yt-dlp driver, checksum-verified install (tested with stubs and a mock server)
  hotkeys.rs / hotkeyrun.rs  hotkey combos and defaults (pure, tested) and the Windows registration
  subs.rs / subsrun.rs   subtitle parser (VTT/SRT, language choice; pure, tested) and worker
  downloadrun.rs         download worker (tray tooltip, downloads.log)
  settings.rs            live settings in config.json (tray changes are saved without touching other keys; has tests)
  paths.rs               %APPDATA%\lemma
  startup.rs             single-instance lock, start-with-Windows (Run key)
  crash.rs               panic hook + UI error sink -> %APPDATA%\lemma\crash.log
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
  `set_hit_rect`), and sends `lemma://over` so the UI knows when to expand.
- The cursor check reads the cursor and window rectangle straight from Win32 and ticks every 16 ms only
  when the cursor is within ~120 px of the pill (60 ms otherwise, 250 ms when there is no media), so the
  idle cost is near zero. VLC is skipped for 2 s after any failed request instead of being retried every poll.
- If you change the canvas size, change it in both `overlay.rs` (`CANVAS_W/H`) and `src/layout.ts`.

## Plain-text lyrics

When LRCLIB has no synced (timed) lyrics for a song under any reading of its name, but does have plain lyrics for the
right song (same length check as synced ones), Lemma shows those instead, as a scrollable block in the big view. They
have no timing, so nothing follows the song: scroll with the mouse wheel (over the text the wheel scrolls instead of
changing the volume; elsewhere in the big view it still changes the volume). Synced lyrics always win: plain ones are
used only when no reading finds synced lyrics. They come from the same LRCLIB responses, so there are no extra
requests.

Plain lyrics are saved as `Artist - Title.txt` in `Lemmabase\lyrics` (or in `%APPDATA%\lemma\lyrics` without a library
folder), never next to your music files. A saved `.txt` is reused offline and is not re-checked for synced lyrics; delete
it if you want Lemma to look for synced ones again. The small island's one-line lyric is not shown for plain lyrics.

## Library folder

Where Lemma keeps what it downloads. On first launch (after installing) Lemma asks for a folder, for example
`E:\Music Arch`, with a Browse button. Inside it Lemma creates:

```
E:\Music Arch\Lemmabase\lyrics\Artist - Title.lrc
E:\Music Arch\Lemmabase\covers\Artist - Title.jpg
```

Files are named by artist and title, not by where the music file is, so the same song is reused wherever it lives and
is looked up offline from then on. Change the folder any time from the tray: **Library folder...** (stored as
`"libraryRoot"` in `config.json`; the old `Lemmabase` stays where it was, nothing is moved or deleted). Skipping the
question keeps the previous behaviour (files next to the music, cache in `%APPDATA%\lemma`). Lyrics and covers already
next to your music files, or in the old cache, are still read; they are just not copied into Lemmabase. If the library
folder is unreachable (an unplugged drive), Lemma falls back to the old places until it is back, and never creates the
folder itself.

## Spotify and YouTube Music

**Lyrics.** Spotify and YouTube Music show up in the Windows media session, so they go through the same lookup as
everything else (library first, then LRCLIB) and are saved in `Lemmabase\lyrics`. Streaming titles are decorated, so
Lemma adds one more reading: first artist only, and "- Remastered 2011", "- Radio Edit" or "(feat. ...)" removed. The
cover stays the player's own.

**Saving songs (off by default).** Tray > **Save playing Spotify / YouTube Music songs**. It needs a library folder
(it asks for one if there is none). After a song has played for about 20 seconds (skipping through a playlist saves
nothing), Lemma saves it as `<your folder>\Downloaded\Artist - Title.m4a`. Songs already there are skipped, and
podcasts, ads and anything over 15 minutes are ignored. In a browser, only pages that report an album (YouTube Music
does, plain YouTube doesn't) or an "Artist - Topic" channel count as music.

How it works: Lemma uses [yt-dlp](https://github.com/yt-dlp/yt-dlp). The first time you turn this on and a song plays,
Lemma downloads `yt-dlp.exe` (about 18 MB) from the official GitHub release into `%APPDATA%\lemma\tools`, checks it
against the release's published SHA-256 sum, and runs `yt-dlp -U` once per session to keep it current. It searches
YouTube for "artist title", keeps the first result whose length is within 4 seconds of the playing song, and saves
YouTube's own m4a audio (no ffmpeg, so no tags or cover are embedded). Progress is in the tray tooltip; details in
`%APPDATA%\lemma\downloads.log`. Switching the toggle off stops a download in progress.

Things to know:
- It is **YouTube's audio, not Spotify's file**: typically 128-160 kbps AAC, and sometimes a different edit than
  Spotify plays. The length check avoids most wrong songs, not all.
- Downloading from YouTube is against YouTube's terms of service. Use it for your own personal listening and decide
  for yourself.
- YouTube needs a JavaScript runtime to be reliable: install Deno (`winget install DenoLand.Deno`, 2.3 or newer) or
  Node 22+, then restart Lemma. Without one, downloads may fail or be limited; `downloads.log` says when none is
  found.
- Config key: `"downloads": true` in `config.json` (the tray writes it).

## Subtitles for videos

Tray > **Subtitles for YouTube and other videos** (off by default, `"subtitles": true` in `config.json`). When a
browser plays something that is not a streamed song (YouTube, a lecture, any video that reports a title and a length
between 1 minute and 4 hours) and has played for a few seconds, Lemma finds the video with yt-dlp (same tool, same
first-use download and checks as song saving, see above), gets its `.vtt` subtitles and shows them in the lyrics
view, line by line, in time with the video. They are cached in `%APPDATA%\lemma\subtitles` (never in your library
folder, so your music lyrics stay clean) and reused next time without the network. Details: `subtitles.log`.

- Language order: **English, then Indonesian, then the video's own** (YouTube's automatic caption in the spoken
  language). Manual subtitles in some other language are not fetched.
- The video is matched by title and length (within 3 seconds), the same way songs are, so a re-upload with a
  different length is not matched. Videos with no subtitles are not searched again in the same session; **Retry
  lyrics and cover for this track** clears that.
- Real lyrics win: if lyrics were already found for the item, subtitles don't replace them. The **Fetch lyrics** switch
  and the lyrics on/off button also hide subtitles, since they use the same view. The same Deno/Node note applies.
- Needs the video to be playing in a browser that reports it to Windows (Chrome, Edge, Firefox, Brave, Opera, Vivaldi).

## App icon

A lemon slice on a dark rounded square, in `src-tauri/icons` (`icon.ico` with 16-256 px sizes, plus PNGs). It is the
installer, exe and tray icon.

## Whole library and retries

Tray > **Lyrics and covers**:
- **Download lyrics for the whole VLC playlist** / **Download covers for the whole VLC playlist** (for offline play)
  walk everything in VLC's playlist (local files only) in the background, using the same lookup, matching and save
  rules as above (into the library when one is set). Tracks that are already stored are skipped instantly. Add your music folder to VLC's playlist first
  (drag the folder in), keep VLC's web interface on, then click. Progress shows in the tray tooltip; click the item
  again to stop. Covers take longer (iTunes is limited to about 20 requests a minute). Details go to `lyrics.log` /
  `covers.log`. In this mode VLC's display name and file name are used for matching (tags aren't read), and VLC's
  duration still guards against wrong songs. Covers are also saved for tracks that have embedded art (the embedded one
  is what the island shows).
- **Retry lyrics and cover for this track** forgets the "not found" memory and asks again, for when LRCLIB or iTunes
  gained the song, or a lookup failed.

## Hotkeys

Global, so they work whichever app has focus. All use Ctrl+Alt:

| Keys | Action |
|---|---|
| Ctrl+Alt+K | Play / pause |
| Ctrl+Alt+J | Previous track |
| Ctrl+Alt+L | Next track |
| Ctrl+Alt+H | Show / hide the island |
| Ctrl+Alt+P | Pin / unpin |
| Ctrl+Alt+Y | Lyrics on / off |
| Ctrl+Alt+C | Click-through on / off |
| Ctrl+Alt+[ | Lyrics earlier (-250 ms) |
| Ctrl+Alt+] | Lyrics later (+250 ms) |
| Ctrl+Alt+0 | Reset lyrics timing |
| Ctrl+Alt+M | Next monitor |
| Ctrl+Alt+A | Next position (centre / left / right) |
| Ctrl+Alt+S | Save playing Spotify / YouTube Music songs on / off (asks for a library folder if none) |
| Ctrl+Alt+R | Retry lyrics and cover for this track (VLC and Spotify / YouTube Music) |

Play / pause, previous and next control the player the island is showing (Windows media session or VLC), the same as
its buttons. Show / hide used to be Ctrl+Alt+L; if your `config.json` still sets `"showHide": "Ctrl+Alt+L"`, that
wins and Next is skipped (see `hotkeys.log`): remove the entry or pick another combo.

The others do the same thing as the matching tray items, and the tray check marks follow. To change one, add a `hotkeys`
object to `%APPDATA%\lemma\config.json` and restart Lemma:

```json
"hotkeys": { "retry": "Ctrl+Alt+F5", "pin": "" }
```

Names: `showHide`, `pin`, `lyrics`, `clickThrough`, `earlier`, `later`, `resetTiming`, `monitor`, `position`,
`saveSongs`, `retry`, `playPause`, `prev`, `next`. An empty string turns that hotkey off. Combos need Ctrl, Alt or Win (so they never steal normal
typing) plus a letter, digit, F1-F24, arrow/Home/End/Page keys, Space, or one of `[ ] ; ' , . / \ - = \``. A combo
that another app already owns, or a typo, is skipped and written to `%APPDATA%\lemma\hotkeys.log`. On some
European layouts Ctrl+Alt is AltGr, which can clash with typing characters; change the combo there.

## Clock and click-through

- **Clock.** The small island shows the time between the cover and the equalizer while something is playing (nothing
  is shown when nothing plays). Tray > **Clock in the small island** (on by default, `"clock": false` in `config.json`
  turns it off). The format (12 or 24 hour) comes from the system language/region of WebView2; if it shows the wrong
  one, tell me and it can be forced.
- **Click-through.** Tray > **Click-through (fades when hovered)** (off by default, `"clickThrough": true`). The whole
  island ignores the mouse, so clicks go to whatever is underneath, and while the cursor is over it the island fades
  to 50%. It does not open on hover in this mode. This is different from hiding it (Show / hide in the tray). Since
  you can't click the island in this mode, the tray is the way back. While the VLC or library setup panel is open,
  click-through pauses so you can use the panel.

## Monitor and position

Tray > **Monitor** cycles through your displays (the choice is remembered by display name; if it is unplugged the island
goes back to the primary one). Tray > **Position** cycles Centre / Left / Right (the widest view keeps a 16 px gap to the
screen edge). Saved as `"monitor"` and `"align"` in `config.json`.

## Cover art

When the player gives no cover (typical for local files in VLC), Lemma fetches one, the same way as lyrics:

1. the library, `<your folder>\Lemmabase\covers\Artist - Title.jpg` (or `.jpeg` / `.png`),
2. an image next to the music file with the same name: `Song.jpg`, `.jpeg` or `.png`,
3. a cached copy in `%APPDATA%\lemma\covers`,
4. the web: the [iTunes Search API](https://performance-partners.apple.com/search-api) (no key), then
   [MusicBrainz](https://musicbrainz.org/doc/MusicBrainz_API) + [Cover Art Archive](https://wiki.musicbrainz.org/Cover_Art_Archive/API).
   A hit is saved **in the library** (with no library folder: as `Song.jpg` next to the music file, cache folder if that
   isn't writable). Existing images are never overwritten.

Notes:
- A cover the player provides (embedded art, Spotify, browsers) always wins; the web is only asked when there is none.
- Songs are matched by title plus artist or length, so a cover version or a same-titled song doesn't get the wrong picture.
  Uses the same readings as lyrics (tags, file name, title tag).
- Folder images like `Folder.jpg` / `AlbumArtSmall.jpg` (Windows Media Player leftovers) are ignored on purpose.
- Requests are throttled to the services' published limits (iTunes ~20/min, MusicBrainz 1/s), so a long skip-through
  fills in covers gradually.
- Deezer isn't used: its developer FAQ says images may not be stored. Apple's and MusicBrainz's terms are also yours to
  check if you care; this is meant for personal use on your own library.
- Log: `%APPDATA%\lemma\covers.log`. Tray > **Fetch cover art** (or `"covers": false` in `config.json`) turns it off.

## Crashes

- If the island vanishes or misbehaves, look at `%APPDATA%\lemma\crash.log`. Rust panics (any thread) and UI render errors land there.
- The UI is wrapped in an error boundary and remounts itself ~1.5 s after a render error; a panic inside a lyrics lookup is caught and the worker carries on. Release builds no longer abort on panic.

## Notes

- Cover art is sent to the UI as a base64 data URL with every state event, including seeks.
- The equaliser follows the real audio: Windows' "what you hear" capture (WASAPI loopback) of the default playback
  device, analysed into four bands (bass, low-mid, high-mid, treble). It only runs while the island is visible and
  something is playing, so it costs nothing otherwise, and it reconnects when you change the default output.
  Nothing is recorded or stored; the audio is only used to compute four numbers. Tray > **Live equalizer** turns it off
  (the bars then use a decorative animation, as they do in the browser demo or if capture fails; `crash.log` says why).
- To change the icon, run `npx tauri icon your-logo.png`.
- Controls depend on what the source app supports (some browsers ignore seek or previous).
