# Lemma

A dynamic-island style media overlay for Windows and Linux (Debian/Ubuntu, Fedora, Arch). Tauri 2 (Rust) + React + TypeScript + Motion.

[![Download Lemma for Windows](https://img.shields.io/badge/Download-Lemma%20for%20Windows-f5c518?style=for-the-badge&logo=windows&logoColor=black)](https://github.com/berkahyanz17/Lemma/releases/latest/download/Lemma-latest.exe)
[![Download Lemma for Linux](https://img.shields.io/badge/Download-Lemma%20for%20Linux-f5c518?style=for-the-badge&logo=linux&logoColor=black)](https://github.com/berkahyanz17/Lemma/releases/latest/download/Lemma-latest.deb)
[![Latest version](https://img.shields.io/github/v/release/berkahyanz17/Lemma?style=for-the-badge&label=latest&color=333)](https://github.com/berkahyanz17/Lemma/releases/latest)

Each button downloads the newest build directly (no account needed).

- **Windows:** run the installer. SmartScreen shows "unknown publisher" once because it isn't code-signed: More info > Run anyway.
- **Debian / Ubuntu:** `sudo apt install ./Lemma-latest.deb`
- **Fedora:** `sudo dnf install https://github.com/berkahyanz17/Lemma/releases/latest/download/Lemma-latest.rpm`
- **Arch / CachyOS / EndeavourOS:** `curl -LO https://github.com/berkahyanz17/Lemma/releases/latest/download/PKGBUILD && makepkg -si` (in an empty folder)

On GNOME the tray icon also needs the AppIndicator extension; see "Linux" below.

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
The first time you rest the cursor on the expanded island for about 2 s, a small hint says "Scroll to change volume"; it never shows again once you have used the wheel (`volumeHintSeen` in `config.json`; delete the key to see it again).

Mouse wheel in the expanded view: over the **progress bar** it seeks (5 s per notch, up = forward);
anywhere else on the island it changes the volume: **VLC's own volume** while VLC is the player (5% per notch, and a short "VLC volume 60%" shows), otherwise the **system volume** (the same as your keyboard's volume keys, so Windows shows its usual volume popup).

With VLC as the player, a line **Up next: <title>** shows between the two times in the expanded and lyrics views (click it to skip ahead), and hovering **Next** lists the next three tracks. It is read from VLC's playlist once per track, and hidden while shuffle is on (the order is then unknown) or when the playing file isn't in the playlist. Tray > Appearance > **Show Up next (VLC)** turns it off (`"upNext": false`).

**Full-screen lyrics:** the corner button in the expanded view (or the tray row, or Ctrl+Alt+V) opens a borderless full-screen window on the island's monitor: big lyrics that keep the current line in the middle, the background and text colours of **your chosen theme** (all eight; Mint is light with dark text, Vibrant uses the cover colour), cover, title and artist on top, controls and progress below. Click a line to jump there, scroll to look around (it returns to the current line after 3 s), Esc, the × or Ctrl+Alt+V closes it. Plain lyrics scroll as a column. The window exists only while it is open.

While VLC is the player, the expanded view also has a **shuffle** and a **repeat** button beside Previous and Next (lit when on). Repeat cycles off, repeat the playlist, repeat this song. They need VLC's web interface (see VLC setup); other players don't show them.

A small **×** at the top right quits Lemma: the first click turns it into "Quit?", a second click within 3 s quits.

The accent colour (equaliser, progress bar, active buttons) follows the cover: its dominant saturated colour, lightened to read on black. Colourless covers (greys, black and white) keep white.

The overlay is click-through everywhere except over the pill, never takes focus, stays out of
Alt-Tab and the taskbar, and hides itself while a fullscreen app or game is running.
Tray icon (groups are one level deep, and each row shows its hotkey at the right):

- **Show / hide Lemma**
- **Identify song** (top level, works while the island is hidden)
- **Lemma**: Look island (the way back to every island switch), Click-through, Stop (VLC)
- **Lyrics and covers**: Fetch lyrics, Fetch cover art, download lyrics / covers for the whole VLC playlist
- **Music library**: Library folder..., VLC setup..., Identify setup...
- **System**: Start with Windows, Check for updates, Open logs folder
- **Quit** (quits at once)

Update 35 cut the tray to system things: clock, Up next, equalizer, Tools island, volume, shuffle, repeat, Fix this song and Name this file are gone from it (they live in the Look and Tools islands and have hotkeys). Island on/off switches are in the Look island; Ctrl+Alt+I and the tray's Look island row are the way back. The main island has no switches. Update 35 also: the Tools volume buttons work like the mouse wheel (VLC volume or Windows volume, with the short 1.2 s "VLC volume N%" hint instead of a 6 s message; the hotkeys use the same short hint); the Tools island has a lyric timing strip (current line and offset such as "+0.5 s"), two-line captions that say what each button does, and no Lyrics on/off or Full screen buttons (the main island has them); full-screen lyrics now start at the playing line (the stored position was stale until a click); **Start with Windows** is more reliable: it clears Windows' "disabled" flag for the startup entry, starts with `--autostart` and waits about 8 s at login, rewrites the entry's path at every start, and logs to `startup.log`.

Update 33 trimmed the tray: a row is only gone when its island button and a hotkey both exist (play/pause, previous, next, pin, lyrics on/off, full screen, lyrics timing, retry, layout, arrange, monitor, themes, save songs). They all still work from the Tools and Look islands and their hotkeys. Hover a button on the main island for a moment and its name and hotkey show; the Tools and Look islands show it on a line at the bottom at once.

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

No Rust toolchain on the machine? Push the project to GitHub: the **Build installer** workflow
(`.github/workflows/build.yml`) builds it and publishes it under Releases (see Updates).

Once installed:
- Only one Lemma runs at a time; launching it again does nothing.
- Tray icon > **Start with Windows** adds or removes it from your login items (`HKCU\...\Run`, no admin needed).
- Config, logs and caches live in `%APPDATA%\lemma`, and your library (lyrics and covers) in the Lemmabase folder you choose on first launch, so both survive updates and uninstalls.
- The installer isn't code-signed, so Windows SmartScreen shows "unknown publisher" once: More info > Run anyway.
- Replace the placeholder icons with `npx tauri icon your-logo.png` before you build, if you care about the look.

## Updates

Every push to `main` builds an installer on GitHub and publishes it as the newest release (workflow
`.github/workflows/build.yml`, README-only pushes are skipped). Nothing to set up: Lemma looks at
`berkahyanz17/Lemma` by default (`"updateRepo": "owner/name"` in `%APPDATA%\lemma\config.json` points it at a fork).

**Versions.** The version is the number in the `VERSION` file plus the build number: `VERSION` = `0.16` gives
0.16.1, 0.16.2, ... (the build number is GitHub's run number, so it only grows). Edit `VERSION` to start a new
series (the suggestion is: minor = the update number, so Update 17 means `0.17`). Local `npm run tauri build`
builds still say 0.1.0, which is older than every published build.

**Releases.** Each build publishes `Lemma_<version>_x64-setup.exe` (what the updater downloads) and
`Lemma-latest.exe` (a fixed name, used by the download button), and deletes the older releases and their tags, so
the Releases page only has the newest build.

Then, 45 seconds after start and every 12 hours, Lemma asks GitHub for the latest release. If it is newer than the
running version, the island says so and the tray item **System > Check for updates** turns into **Update to
v0.16.7 (click to install)**; clicking it downloads the installer to your temp folder, starts it and quits Lemma so
it can be replaced. The installer is only ever downloaded from `github.com/<repo>/releases/download/...`.

Clicking **Check for updates** tells you the result on the island: *Lemma is up to date*, *Update vX available*,
*No release published yet*, *Can't read the latest release*, or *Couldn't check for updates*. Every check, manual
or automatic, is written to `%APPDATA%\lemma\update.log`. There are no signing keys involved, so the trust is
GitHub's HTTPS plus your own repo; only point `updateRepo` at a repo you control.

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
  `Artist - Title` and `Title - Artist`. A search hit must be within 3 s of the track's length **and be the same
  song**: the title has to match (a live, remix, acoustic, karaoke or sped-up version counts as another song) and so
  does the artist, and a hit on the album the player reports wins over one that isn't, so a bare title like
  `Best Part.mp3` can't pick up a different song with the same name. The cover lookup is just as strict: another
  artist's cover version, or a live version, is never taken. YouTube videos in a browser rarely match.
  Wrong anyway? Use **Fix this song** (see "Whole library and retries").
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
  main.tsx               entry point
  components/
    Lemma.tsx            state machine + morphing pill (Motion springs)
    parts.tsx            cover art, equaliser, progress bar, controls
    VlcSetup.tsx, LibrarySetup.tsx, FixSong.tsx  VLC password hint / library folder / "Fix this song" forms
    ErrorBoundary.tsx    remounts the UI after a render error
  hooks/
    useMedia.ts          subscribes to the native media state
    useLyrics.ts         lyrics for the current track + which line is current (timer-based, no per-frame polling)
    useCover.ts          web cover for the current track when the player has none
    useSettings.ts       live settings from the tray
    useAccent.ts         accent colour from the cover (canvas, 24x24 sample; see lib/accent.ts)
    useClock.ts, useVlcLink.ts, usePersisted.ts
  lib/
    bridge.ts            invoke/listen wrappers (no-ops outside Tauri)
    layout.ts            pill sizes per state, hit-test rect  <- tweak sizes here
    types.ts, accent.ts
    viz.ts               shared listener for live equaliser levels
  styles/                index.css imports base, rows, equalizer, expanded, lyrics, controls, setup, themes (per-theme colours)
src-tauri/src/           one folder per feature; a folder's mod.rs is its main file
  lib.rs                 module list and Tauri command registration
  platform/              all direct operating-system code (build problems on one system point here)
    mod.rs               the calls the rest of the app uses (volume keys, fullscreen check, hotkeys, master volume, media `Reader`); no cfg needed by callers
    win/                 Windows: gsmtc.rs (media sessions + commands), wasapi.rs (audio capture, runs only while needed), win32.rs (overlay styles, focus, fullscreen, hotkey calls), volume.rs (master volume)
    other/demo.rs        fake media source for non-Windows builds
  shell/                 the app around the island
    overlay.rs           placement, click-through hit testing, tray, hotkey actions
    log.rs               every log file: `Log` enum, time stamps, roll to `.log.1` at 256 KB (has tests)
    startup.rs           single-instance lock, start-with-Windows (Run key)
    settings.rs          live settings in config.json (tray changes are saved without touching other keys; has tests)
    paths.rs, crash.rs   %APPDATA%\lemma; panic hook + UI error sink -> crash.log
  media/                 where the music comes from
    mod.rs               media thread: poll both sources, emit on change, Tauri commands
    model.rs             shared state/command types
    vlc.rs               VLC source over its HTTP interface, incl. playlist listing (std-only client, has tests)
  lyrics/
    mod.rs               lyrics worker thread: lookups off the media thread, pushes results to the UI
    lrc.rs               LRC parser, LRCLIB client (ureq), save-beside-file / cache logic (has tests)
    fit.rs               "is this hit the same song?" (title, version, artist), shared with cover/ (pure, tested)
  cover/
    mod.rs               cover art lookup: iTunes, MusicBrainz/CAA, save-beside-file / cache (has tests)
    coverwork.rs         cover worker thread, mirrors lyrics/mod.rs
  library/               Lemmabase folder and the background lookups
    mod.rs               Lemmabase paths (pure, tested)
    librarycmd.rs        library folder commands and the folder picker
    picks.rs, fixcmd.rs  songs picked by hand (picks.json, pure and tested) and the "Fix this song" commands
    schedule.rs          lookup queue: current track first, back-off retries
    batch.rs, batchrun.rs  playlist batch loop (progress, stop) and its background runner
  download/              saving streamed songs
    mod.rs               when a download starts (pure, tested)
    kind.rs              which items are streamed songs
    ytdlp.rs, sha256.rs  yt-dlp driver, checksum-verified install (tested with stubs and a mock server)
    tags.rs              writes title/artist/album/cover into the saved m4a (std-only MP4 writer, tested)
    downloadrun.rs       download worker (tray tooltip, downloads.log)
  viz/                   equaliser
    mod.rs               audio -> equaliser bands: FFT, smoothing (pure, has tests)
    vizrun.rs            capture thread + `viz://bands` events, `set_viz` from the UI
  hotkeys/               hotkey combos, defaults and display text (pure, tested); hotkeyrun.rs is the Windows registration; commands.rs tells the UI the active keys
  update/                updater.rs (GitHub Releases check, version compare, installer download; has tests), updaterun.rs (schedule + tray item)
```

Added since this tree was drawn (Updates 22 to 45):

- `src/components/`: `Lemma.tsx` (state machine), `Expanded.tsx`, `Layer.tsx`, `islands/` (`MainIsland`, `OtherIsland`, `IdentifyIsland`, `LookIsland`, `look.ts`), `ToolsPanel.tsx` (Tools island), `FullLyrics.tsx`, `FullBackground.tsx` + `BackgroundSetup.tsx` (Update 44), `GameHost.tsx`, `IdentifySetup.tsx`, `FixSong.tsx`, `parts.tsx`.
- `src/lib/`: `mode.ts`, `arrange.ts`, `fullscroll.ts`, `flower.ts`, `rate.ts` (playback speed helper), `web.ts`, `games/`; `src/hooks/`: `useArt`, `useArrangement`, `useIdentify`, `useSleep`, `useHotkeys`, `useVolumeUi`, `useFlash`, `useHover`, `useSetupPanel`.
- `src-tauri/src/platform/linux/`: `mpris.rs` (zbus), `audio.rs` (`parec`), `sys.rs` (`pactl`), `autostart.rs`, `gnome.rs` (hotkeys as GNOME custom shortcuts).
- `src-tauri/src/background/`: `mod.rs` (pure: fit, kind, clamps), `bgrun.rs` (commands `bg_pick`/`bg_clear`/`bg_set`, asset scope).
- `src-tauri/src/library/`: also `offsets.rs` + `offsetrun.rs` (lyric timing per song), `playlist.rs` (VLC playlist from a folder).
- `src-tauri/src/identify/`: `landmark.rs`, `lmkstore.rs`, `indexer.rs`, `gemini.rs`, `pace.rs`, `wav.rs`, `identifyrun.rs`, `indexrun.rs`. `fingerprint/`: `decode.rs`, `acoustid.rs`, `names.rs`, `fingerprintrun.rs`. `sleep/`: `plan.rs`, `sleeprun.rs`, `volume.rs`. `shell/hit.rs`.

## How it fits together

- `media/mod.rs` polls the media session every 400 ms on its own thread and emits `media://state` only
  when the track, play state or cover changes, or the position jumps (a seek). Between events the UI
  extrapolates the progress bar itself.
- The window is a fixed transparent 480x270 canvas. `shell/overlay.rs` tracks the cursor and toggles
  click-through depending on whether it is inside the pill's rectangle (reported by the UI via
  `set_hit_rects`, one rectangle per island), and sends `lemma://over` so the UI knows when to expand.
- The cursor check reads the cursor and window rectangle straight from Win32 and ticks every 16 ms only
  when the cursor is within ~120 px of the pill (60 ms otherwise, 250 ms when there is no media), so the
  idle cost is near zero. VLC is skipped for 2 s after any failed request instead of being retried every poll.
- If you change the canvas size, change it in both `shell/overlay.rs` (`CANVAS_W/H`, now 860x290) and `src/lib/layout.ts`.

## Lyric timing per song (Update 40)

Earlier/later (Ctrl+Alt+[ and ]) and reset (Ctrl+Alt+0) now belong to the song on screen. The amount is saved in `offsets.json` (in `<library>\Lemmabase`, or `%APPDATA%\lemma`) and comes back when that song plays again; a song you never adjusted starts at 0. Full-screen lyrics use the same timing as the island.

## Animated background (Update 44)

In the full-screen lyrics (Ctrl+Alt+V) the gear button beside the close button opens "Background": choose an mp4, webm, gif, png or jpg from your own files, then set opacity, shadow (darkening), blur and how it fills the screen (Fill, Fit, Stretch, Centre). Changes show at once. The video is silent, loops and pauses while the song is paused. Config keys: `bgFile`, `bgOpacity`, `bgDim`, `bgBlur`, `bgFit`. Linux needs the system's video codecs for mp4 (webm and gif work without).

## Plain-text lyrics

Full-screen mode shows them as big text that scrolls with the song's progress (the wheel holds it for 3 s). With no lyrics at all the full screen is one centred stack: cover, title, artist, progress and controls.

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
YouTube's own m4a audio (no ffmpeg). Once the file is saved, Lemma writes the **title, artist, album and cover** the
player reported into it (with a small built-in tag writer, still no ffmpeg), so other players show the song properly.
It stays an m4a; if a file looks unusual it is left untagged and `downloads.log` says why. Progress is in the tray tooltip; details in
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
- **Retry lyrics and cover for this track** (Ctrl+Alt+R) forgets the "not found" memory and asks again, for when
  LRCLIB or iTunes gained the song, or a lookup failed.
- **Fix this song...** is for when Lemma shows the lyrics or cover of another song. The island opens a small form with
  the playing track as a search; it lists what LRCLIB knows (songs with synced lyrics first). Click the right one and
  Lemma looks the track up as that song, for lyrics and cover alike, from now on, also after a restart. What was
  stored under the old guess is left alone but no longer used. The pick is saved in `Lemmabase\picks.json` (or
  `%APPDATA%\lemma\picks.json` with no library folder), keyed by the music file (VLC) or the title and artist. Open
  the form again and press **Use automatic** to forget the pick.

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
| Ctrl+Alt+A | Next layout (Centre, Left, Right, Row, Staggered V, Fan) |
| Ctrl+Alt+N | Arrange the islands: swap or rotate which one has the centre (one island: Centre / Left / Right) |
| Ctrl+Alt+I | Cycle the islands: both, Identify only, Games only, none |
| Ctrl+Alt+S | Save playing Spotify / YouTube Music songs on / off (asks for a library folder if none) |
| Ctrl+Alt+R | Retry lyrics and cover for this track (VLC and Spotify / YouTube Music) |
| Ctrl+Alt+T | Next theme |
| Ctrl+Alt+F | Shuffle on / off (VLC) |
| Ctrl+Alt+O | Repeat: off, playlist, this song (VLC) |
| Ctrl+Alt+V | Full-screen lyrics on / off |
| Ctrl+Alt+X | Stop playback (VLC only; the track goes back to its start) |
| Ctrl+Alt+Z | Sleep timer: off, 15, 30, 45, 60, 90 minutes, off... |
| Ctrl+Alt+= | Volume up (VLC: 5% of VLC's own volume; other players: Windows volume) |
| Ctrl+Alt+- | Volume down (same) |
| Ctrl+Alt+Q | Quit Lemma: press twice. The first press shows "Quit Lemma?" on the island, a second press within 3 s quits |

Play / pause, previous and next control the player the island is showing (Windows media session or VLC), the same as
its buttons. Show / hide used to be Ctrl+Alt+L; if your `config.json` still sets `"showHide": "Ctrl+Alt+L"`, that
wins and Next is skipped (see `hotkeys.log`): remove the entry or pick another combo.

The others do the same thing as the matching tray items, and the tray check marks follow. The tray and the button hints show the hotkeys that are really active (one that Windows refused is not shown). To change one, add a `hotkeys`
object to `%APPDATA%\lemma\config.json` and restart Lemma:

```json
"hotkeys": { "retry": "Ctrl+Alt+F5", "pin": "" }
```

Names: `showHide`, `pin`, `lyrics`, `clickThrough`, `earlier`, `later`, `resetTiming`, `monitor`, `position`,
`saveSongs`, `retry`, `playPause`, `prev`, `next`, `quit`, `theme`, `shuffle`, `repeat`. An empty string turns that hotkey off. Combos need Ctrl, Alt or Win (so they never steal normal
typing) plus a letter, digit, F1-F24, arrow/Home/End/Page keys, Space, or one of `[ ] ; ' , . / \ - = \``. A combo
that another app already owns, or a typo, is skipped and written to `%APPDATA%\lemma\hotkeys.log`. On some
European layouts Ctrl+Alt is AltGr, which can clash with typing characters; change the combo there.

## Clock and click-through

- **Clock.** The small island shows the time between the cover and the equalizer while something is playing (nothing
  is shown when nothing plays). Tray > **Clock in the small island** (on by default, `"clock": false` in `config.json`
  turns it off). The format (12 or 24 hour) comes from the system language/region of WebView2; if it shows the wrong
  one, tell me and it can be forced.
- **Clock island in click-through mode.** While click-through is on, the small island stays on screen even when
  nothing plays or after the pause auto-hide: the cover on the left (the lemon logo when there is none), the time, and the equalizer bars on the right,
  which rest when nothing is playing. It is only an ornament (it can't be clicked). With click-through off nothing
  changes. Hide it with Show / hide as usual.
- **Click-through.** Tray > **Click-through (fades when hovered)** (off by default, `"clickThrough": true`). The whole
  island ignores the mouse, so clicks go to whatever is underneath, and while the cursor is over it the island fades
  to 50%. It does not open on hover in this mode. This is different from hiding it (Show / hide in the tray). Since
  you can't click the island in this mode, the tray is the way back. While the VLC or library setup panel is open,
  click-through pauses so you can use the panel.

## Monitor and position

Tray > **Monitor** cycles through your displays (the choice is remembered by display name; if it is unplugged the island
goes back to the primary one). Tray > **Layout** (Ctrl+Alt+A) cycles Centre / Left / Right / Row / Staggered V / Fan. Left and Right keep a 16 px gap to the
screen edge; the last three only differ when more than one island is out (see below). Saved as `"monitor"` and `"align"` in `config.json`.

## Islands (Update 23)

A small **Look** island comes out beside the main one while it is open (hover or pinned), for any player. Tray >
Appearance > **Look island** or **Ctrl+Alt+I** turns it off (`"queueIsland": false`, the key keeps its old name). It replaced
the Games island of Update 31, which replaced the Up next island of Update 23; the "Up next:" line on the main island (VLC) stays. A click on a small island brings it to the centre; **Ctrl+Alt+N** (tray: Arrange islands) swaps the
centre one with the other (three islands: centre trades with the left, then the right one, six presses for all six orders; more than
three rotate by one). With a single island Ctrl+Alt+N moves it Centre / Left / Right. The order is remembered.
With more islands than fit in a row beside the main one (up to five in all), the extra ones wrap into a second row under the first small island of that side, so none covers another (the Fan layout still tucks them behind on purpose). Layouts: Row (islands centred on one line), Staggered V (small ones lower), Fan (small ones tucked behind, tilted).

## Sleep timer and generated covers (Update 34)

**Sleep timer.** Ctrl+Alt+Z (or the moon button in the Tools island) cycles off, 15, 30, 45, 60, 90 minutes. The time left shows as a small "z 23m" chip beside the clock in the small island and in the Tools caption. In the last 30 seconds the volume fades to zero (VLC: its own volume; any other player: the Windows master volume), then the player is paused and the island says "Sleep timer: paused"; a second later the volume is put back so the next play is not silent. It is also put back when you change or cancel the timer, when Lemma quits, and at the next start if Lemma crashed mid-fade (the old volume is kept in `sleep-volume.txt` while a fade runs). The timer lives in memory only and keeps running if you pause by hand. If Windows will not tell Lemma the volume, the fade is skipped and the music is still paused.

**Generated cover.** A song that has lyrics but no cover (no art from the player, none found) gets a flower drawn locally (`lib/flower.ts`) instead of the lemon: rose, sunflower, lotus, lavender, daisy or sakura, on a background colour (warm, sunny, cool, night, fresh, soft). The flower comes from keywords in the title and the lyrics, half each; the colour mood is picked the same way, otherwise it follows the flower. The same song always gets the same picture. No network, nothing saved. It is only a picture: the island colours still come from real covers.

## Look island (Update 33)

The Look island holds everything about how Lemma looks, in one panel: eight theme dots (the one in use is ringed), chips for Clock, Up next, Equalizer, Click-through and the Tools island (lit = on), Layout (each press goes to the next one), Arrange, Monitor, and the four games. A line at the bottom names the thing under the cursor and its hotkey. Shuffle and repeat now also show beside the transport buttons for a web or system player, but only when the player says it can (most browser tabs will not). Controls come from Windows' media session; if a button does nothing, the player ignores the request.

## Mini games (Update 31)

Click the small Look island to bring it to the centre, then pick (in its bottom row) **Lemonash** (a lemon runs, a click jumps over the spikes),
**Flymon** (click to flap through the gaps), **Mack** (click to drop the sliding block on the tower) or **Zest** (click when the
needle is over the zone). Mouse only, one click is the whole control. The island grows to the size of the game; the cross goes
back to the menu. Each song has its own level (the same song always gives the same one) and its own best score (kept in the
browser storage of the overlay). The game pauses when the cursor leaves it, when the islands close, or when any Lemma hotkey or
tray row is used; a click resumes. Colours follow the theme. The games do not work in click-through mode (the island ignores
the mouse there).

## Name a VLC file from its sound (Update 26)

For a local file with missing or wrong tags, Lemma can work out what song it is from the audio. It decodes the first two minutes
on your PC (mp3, m4a, flac, ogg, wav), makes a Chromaprint fingerprint and asks **AcoustID** (free). Only the fingerprint
and the length are sent, never audio. The answer (title, artist, album) is saved in `<library>\Lemmabase\names.json` and used for the
display and for the lyrics and cover lookups, also after a restart.

- Get a free application key at acoustid.org/new-application and paste it in tray > Music library > Identify setup... (second field).
  It is stored in `config.json` as `acoustidKey` and never goes to the UI or the repo.
- Tray > Lyrics and covers > **Name this file from its sound (VLC)** names the file on screen.
- With a key saved, a playing VLC file with no artist or no title is named automatically, once per run.
- Short or noisy recordings may not match; AcoustID knows studio recordings best. Log: `fingerprint.log`.

## Other players (Update 25, arranged since Update 28)

When several players are playing at once (Spotify, YouTube and YouTube Music in the browser, VLC, ...), the one on show is
the main island and every other playing one gets a small island while the main island is open (up to 3 extra, 5 islands
in all). They are part of the arrangement now: **Ctrl+Alt+N** (or a click on a small island) brings the next player to the
centre **and switches to it**, so its lyrics, cover and controls show on the main island and the one you left becomes a small
island. All six layouts (Ctrl+Alt+A) show them. Each player keeps its place when its title changes, and two tabs of the
same browser are told apart.

- Windows only lists players that have a media session; a paused tab can vanish from the list, and only playing players
  get an island. When Windows itself switches to another player and the main one was in the centre, the new one takes the centre.
- Caveat: Windows tells us the "current" player by app name only, so with two tabs of one browser the first one is taken
  until you pick the other; the order Windows lists sessions in decides which tab is "#0" and "#1".
- Switching takes about half a second (the lyrics and cover are looked up again).

## Playback speed (Updates 43 and 45)

The Tools island has two buttons, **Slower (-)** and **Faster (+)**, each showing the current speed under its icon. Steps: 0.5x, 0.75x, 1x, 1.25x, 1.5x, 2x. Past 2x (Faster) or below 0.5x (Slower) the speed goes back to 1x. Lyrics and clocks follow the speed. Works in VLC and in Windows/MPRIS players that accept a rate. Browsers (Chrome, YouTube) and Spotify don't take a speed over the media session: the buttons say "Speed can't be changed", and after each press Lemma checks that the speed really changed ("Speed unchanged" if the player ignored it). A browser extension would be needed for those; not built.

## Tools island (Update 32)

The Identify island is now the **Tools island**. Beside the main island it is a small "Tools" button (the Identify button is on it, tap = listen once, hold = auto); click the rest of it to bring the full island to the centre. Rows of icon buttons, and a line at the bottom that names the button under the cursor and its hotkey: **Identify**, Fix this song, Name this file from its sound (VLC only), Retry lyrics and cover, Save this song now, Save songs automatically (lit when on); earlier, later, reset timing (with the current lyric line and offset shown between them); volume down/up (all players); VLC setup (VLC only); sleep timer; Check for updates (the result shows on the island). Each button has a two-line caption: name plus hotkey, and what it does. Stop (VLC only) has a hotkey (Ctrl+Alt+X) and a tray row (Control > Stop), no island button.

## Identify a song (Update 24, library matching since Update 37)

The **Identify** button on the Tools island listens to what your PC plays for about 15 seconds. **Tap** = listen once (a thin
arc shows the time, rings follow the loudness). **Hold** = auto mode: it listens again every 30 s to 90 s, shows **AUTO**, and
stops after 20 tries. A match slides in with title and artist; the second line says where it came from. It tries three sources in order:

1. **Your own library (no key, nothing leaves the PC).** In the background (first run 60 s after start, then every 10 min) Lemma learns
   the songs in VLC's playlist and in `<library>\Downloaded`: it decodes each file once, finds the loudest spectrum peaks, pairs them
   into 24-bit hashes (two frequencies and the gap between them) and stores them in `%APPDATA%\lemma\landmarks\` (about 70 KB a song, one
   file per song, re-learned if the file size changes). A clip from **any point** of a song is matched by voting on the time offset all
   shared hashes agree on. It only knows songs you have. Shown as "Artist · your library"; the title and artist come from the VLC
   name or an "Artist - Title" file name.
2. **AcoustID** (optional free key, see Name a VLC file): whole-recording fingerprints, so it rarely knows a clip from mid-song. Offers **Download?** if a library folder is set.
3. **Gemini guess** (optional, your own free Google AI Studio key from aistudio.google.com): only if the first two found nothing. The 15 s
   clip (16 kHz mono WAV) goes to Google, so it is off until you paste a key; the answer is a language model's guess, shown as
   "AI guess" (it can be wrong, and "unknown" counts as no match). The free tier has limits Google can change ("Gemini's free limit is reached for now").

- **Setup:** tray > Music library > **Identify setup...** has the two optional keys (`acoustidKey`, `geminiKey` in `config.json`, never shown in the UI or the repo; a single space removes one). With no keys Identify still works for learned songs; the island says "Set up Identify" only when nothing is learned yet and no key is saved.
- Each try writes the player, position, which source answered and how many votes to `identify.log`.
- A song stored twice (two path spellings, a second copy or a saved download) counts as one song, and the copy with an artist gives the name.
- **Tray > Identify song** works while the island is hidden. The Identify island (`"identifyIsland"`) can be hidden from the Look island.
- **Privacy:** library matching and AcoustID send nothing but a fingerprint (library: nothing at all). Gemini sends audio, only with your key present.
- Code: `identify/landmark.rs` (resample, FFT, peaks, hashes, offset voting), `lmkstore.rs` (file format, find), `indexer.rs` (learn one file), `indexrun.rs` (background learner), `gemini.rs` (REST call), `identifyrun.rs` (the flow).

## Cover art

When the player gives no cover (typical for local files in VLC), Lemma fetches one, the same way as lyrics:

1. the library, `<your folder>\Lemmabase\covers\Artist - Title.jpg` (or `.jpeg` / `.png`),
2. an image next to the music file with the same name: `Song.jpg`, `.jpeg` or `.png`,
3. a cached copy in `%APPDATA%\lemma\covers`,
4. the web: the [iTunes Search API](https://performance-partners.apple.com/search-api) (no key), then
   [MusicBrainz](https://musicbrainz.org/doc/MusicBrainz_API) + [Cover Art Archive](https://wiki.musicbrainz.org/Cover_Art_Archive/API).
   A hit is saved **in the library** (with no library folder: as `Song.jpg` next to the music file, cache folder if that
   isn't writable). Existing images are never overwritten.

**Web players (browsers, YouTube, YouTube Music):** a browser's own thumbnail is often just the browser's logo, so for these players Lemma searches the album art first (the same web sources, with the title tidied: "(Official Video)", "[HD]" and "Artist - Topic" are removed and "Artist - Song" is split). When nothing is found the island shows the **lemon** instead of the thumbnail. Ctrl+Alt+R searches again. Turning covers off in the tray keeps the player's own thumbnail. Plain YouTube videos rarely have album art, so they mostly show the lemon.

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

## Planned

- **Update 36 (done): code structure refactor** (Windows-only code behind `platform/`, log cleanup).
- **Update 37 (done): own song identifier** (library landmarks plus optional Gemini guess).
- **Update 38 (done): Linux version** (Debian/Ubuntu `.deb`, see "Linux").
- **Update 39 (done): identifier fixes** (Gemini model from Google's list, miss diagnostics in `identify.log`).
- **Update 40 (done): lyric timing is remembered per song** (`offsets.json` beside `picks.json`).
- **Update 41 (done): full-screen plain lyrics follow the song, and a centred full screen when there are no lyrics.**
- **Update 42 (done): Fetch lyrics and Fetch cover buttons on the Tools island, and a cover choice (the song's own, always a flower, or none; `"coverMode"` in `config.json`).**
- **Update 43 (done): playback speed (Tools button, 0.5x to 2x, lyrics follow it) and a VLC playlist maker (Tools button, adds a folder's songs to VLC).**
  - Fix: browsers (Chrome/YouTube) and Spotify don't accept a speed over the media session; the Speed button now says "Speed can't be changed" there and checks that the speed really changed.
- **Update 44 (done): animated background for the full-screen lyrics** (video, gif or picture from your own files; gear button in the full-screen window).
- **Update 45 (done): Slower and Faster buttons in the Tools island (0.5x to 2x, then back to normal speed).**
- **Update 46 (done): identifier duplicate fix** (a song stored twice no longer cancels its own match).
- **Update 47 (done): Linux packaging** (`.rpm` for Fedora, Arch `PKGBUILD`).
- **Update 48 (done): KDE Plasma support**, and a fix for Lemma crashing at launch on Linux.
- **Update 49 (done): native Wayland** on KDE Plasma, Sway and Hyprland.
- **Update 50 (done): GNOME fixes**, the island shows up and takes clicks.
- **Update 51 (done): Linux setup forms** fit, and the **video background** plays on Linux.
- **Update 52 (done): click-through fade** on Linux Wayland, and the island hides while a file window is open.
- **Update 53 (done): full-screen lyrics** cover the whole screen on Linux Wayland.
- **Update 54 (done): click-through on Linux Wayland** fades on hover like on Windows, and the small island shows the cover.

**Queue (each needs the owner's go):**

- Then: 1.0.
- Open: the Update 44 background needs the Tauri `protocol-asset` feature, which probably pulls the small `http-range` crate; waiting for the owner's OK (otherwise the feature is reworked or dropped).

## Linux (Update 38)

Every release has a `.deb`, a `.rpm` and an Arch `PKGBUILD` next to the Windows installer (install lines at the top). Each pulls in WebKitGTK 4.1, the Ayatana AppIndicator library, gtk-layer-shell, `parec`/`pactl`, `zenity` and `xdg-utils`. The `PKGBUILD` installs the release's `.deb` and checks its checksum; old releases are deleted, so download a fresh `PKGBUILD` to upgrade. Its template is `packaging/arch/PKGBUILD`. Only the `.deb` route is meant to be tested first; Fedora and Arch have not been tried on a real system.

- **Session:** on KDE Plasma, Sway and Hyprland under Wayland, Lemma runs natively (layer-shell). On GNOME and X11 it runs on X11/XWayland. If the native island misbehaves, start it with `GDK_BACKEND=x11 lemma`. Natively, any fullscreen window covers the island (the full-screen lyrics too), and Sway and Hyprland have no hotkeys. Click-through fades on hover there and on GNOME too (Update 54, experimental).
- **Media:** every MPRIS player on the session bus (Spotify, Firefox, Chromium, Rhythmbox, mpv with mpris...) appears like a Windows session, with shuffle, repeat and seek. VLC is read through its HTTP interface as on Windows (MPRIS VLC is skipped).
- **Equalizer and Identify:** `parec` on the default output's monitor. Volume keys and the wheel use `pactl`.
- **Tray:** KDE Plasma shows it as is. GNOME has no tray by default: install the "AppIndicator and KStatusNotifierItem Support" extension.
- **Hotkeys:** written as GNOME custom shortcuts named "Lemma hotkey N" (command `lemma --hotkey N`, forwarded to the running Lemma over the loopback port). They are rewritten at every start and show up in Settings > Keyboard > Custom shortcuts.
- **Hotkeys on KDE Plasma:** registered with KDE's own shortcut service, listed as "Lemma" in System Settings > Shortcuts, and released when you quit Lemma. `config.json` decides the keys (a change made in System Settings is replaced at the next start). A key KDE already uses is left alone and noted in `hotkeys.log`; on a stock Plasma expect this for Ctrl+Alt+L (lock screen; Lemma's Next) and, with Konsole installed, Ctrl+Alt+T (terminal; Lemma's Theme). To use another key, add for example `"hotkeys": { "next": "Ctrl+Alt+;" }` to `config.json`.
- Other desktops: no hotkeys.
- **Start at login:** `~/.config/autostart/lemma.desktop`.
- **Updates:** "Check for updates" opens the release page (install the new package by hand).
- **Settings and logs:** `~/.config/lemma`.
- **yt-dlp:** the standalone `yt-dlp_linux` build is downloaded to `~/.config/lemma/tools/yt-dlp` and checked against the release checksums.
- Not detected on Linux: full-screen apps (the island stays on top).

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
