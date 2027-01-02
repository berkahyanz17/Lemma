# Lemma: current state (v0.54)

Windows "dynamic island" media overlay. Tauri 2 (Rust + WebView2), React 19 + TypeScript + Vite + Motion.
Repo: github.com/berkahyanz17/Lemma. CI publishes a release on every push to `main` (version = `VERSION` + run number).

## What it does

- Update 48: KDE Plasma hotkeys; fixed the Linux app crashing at launch.
- Update 47: `.rpm` (Fedora) and an Arch `PKGBUILD` on every release.
- Update 46: identifier duplicate fix (copies of a song no longer tie with each other; one file is learned once whatever its path spelling).
- Update 45: separate Slower and Faster speed buttons (badge with the current speed); past 2x or below 0.5x they return to 1x (`next_speed`/`prev_speed`, `tools_run("speed-up"|"speed-down")`).
- Update 44: animated background (video/gif/picture) with opacity, shadow, blur, fit, set from a gear in the full-screen lyrics. Needs the Tauri `protocol-asset` feature (owner's OK on a possible `http-range` crate pending).
- Update 43: playback speed button (VLC, MPRIS, Windows sessions) with lyric clocks scaled by it; "Playlist from folder" adds a folder's songs to VLC.
- Update 43 fix: Speed button reports honestly when the player (Chrome, Spotify) can't change speed.
- Update 42: Tools island has Fetch lyrics / Fetch cover toggles and a cover-look button (`coverMode`: original, flower, none).
- Update 41: full-screen plain lyrics auto-scroll; full screen without lyrics is one centred stack; Tools lyric row no longer overflows.
- Update 40: lyric timing (earlier/later) is saved per song in `offsets.json` and restored when the song changes.
- Update 39: Gemini model picked from Google's list (2.5-flash gave 404); library misses log why (file learned? closest votes).
- Linux (v0.38): `platform/linux/{mpris,audio,sys,autostart,gnome}.rs` (zbus MPRIS, parec, pactl, autostart .desktop, GNOME custom shortcuts via gsettings), `lemma --hotkey N` forwarded over the loopback port, `.deb` CI job, per-OS yt-dlp asset.
- Identifier (v0.37): `identify/landmark.rs` + `lmkstore.rs` + `indexer.rs` + `indexrun.rs` learn VLC playlist and Downloaded songs (landmark hashes in `%APPDATA%\lemma\landmarks`), match a 15 s loopback clip from any point; fallback AcoustID, then optional Gemini guess (`gemini.rs`, own key `geminiKey`, shown as AI guess).
- Refactor (v0.36): `platform/` (facade + `win/` gsmtc, wasapi, win32, volume + `other/demo.rs`) holds all OS code; `shell/log.rs` is the only log writer (`Log` enum, UTC time stamps, rolls to `.log.1`).
- Fixes (v0.35): Tools volume buttons act like the wheel (short hint), autostart hardened (`--autostart`, StartupApproved cleared, 8 s login delay, `startup.log`), Tools island has a lyric timing strip and two-line captions, media state stored every poll (full-screen lyrics in sync), tray cut to system rows (group "Lemma": Look island, Click-through, Stop).
- Name VLC files (v0.26): Symphonia decode + rusty-chromaprint fingerprint, AcoustID lookup, saved in names.json, tray row and auto pass for untagged files.
- Other players (v0.25): one small island per extra playing media session (`MediaState.others`), click = `media_focus`, up to 3.
- Sleep timer + flower cover (v0.34): `sleep/` (`plan.rs` pure, `sleeprun.rs` thread + glue, `volume.rs` Windows master volume via IAudioEndpointVolume), `Action::Sleep` Ctrl+Alt+Z, event `sleep://left`, `Cmd::SetVolume` for VLC; `lib/flower.ts` (pure, six flowers x six moods, deterministic) used by `hooks/useArt.ts` when there is no cover but there are lyrics.
- Look island + tray trim + web shuffle/repeat (v0.33): `islands/LookIsland.tsx` (id `look`, config key still `queueIsland`) with theme dots, chips (`look_set(key, value)` native command keeps the tray check marks in step), layout/arrange/monitor via `action_run`, and the games row; tray lost every row that has an island button and a hotkey; `MediaState.canShuffle/canRepeat` (VLC always, GSMTC from `PlaybackControls`), `Cmd::Shuffle/Repeat` now work on Windows sessions (`TryChangeShuffleActiveAsync`, `TryChangeAutoRepeatModeAsync`; windows feature `Media`).
- Tools island (v0.32): the Identify island is now `components/ToolsPanel.tsx` (icon buttons in three rows plus a caption line with the hovered button's name and hotkey); small version (190x62) when another island has the centre, click brings it. New commands `action_run(key)` (any hotkey action) and `tools_run(id)` (name-file, save-now, update); VLC Stop (`Cmd::Stop`, `Action::Stop` Ctrl+Alt+X, tray row only).
- Mini games (v0.31): Games island (replaces the Up next island; `queueIsland` key kept) with Lemonash, Flymon, Mack, Zest (`lib/games/*`, `components/GameHost.tsx`, `islands/GamesIsland.tsx`); `Lemma.tsx` split into `lib/mode.ts`, `hooks/{useHover,useFlash,useSetupPanel,useVolumeUi}.ts`, `components/{Layer,Expanded}.tsx`, `components/islands/*`; `run_action` emits `lemma://hotkey` "any" (pauses a game).
- Click-through: the small island stays on as an ornament (lemon, time, resting bars) (v0.30).
- Click-through on Linux Wayland fades on hover (experimental), and the small island shows the cover (v0.54).
- Full-screen lyrics follow the theme; web-player covers are searched (title tidied by `cover/clean.rs`), lemon fallback, Ctrl+Alt+R retries (v0.29).
- Other players (v0.28): stable keys (`app#n`), part of the arrangement, the centre player is switched to (`media_focus(kind, key)`); Identify island uses the lemon icon (`src/assets/lemma-lemon.png`).
- Identify (v0.27): AudD removed; the clip is fingerprinted on the PC and AcoustID gets only the fingerprint (experiment, results in identify.log). Island from v0.24: tap/hold, on-demand WASAPI loopback, tray Identify song and Identify setup..., Download? after a match, Ctrl+Alt+I cycles both island toggles.
- Islands (v0.23): Up next island for VLC (`queueIsland`, Ctrl+Alt+I), layouts Centre/Left/Right/Row/Staggered V/Fan (Ctrl+Alt+A), arrangement Ctrl+Alt+N (`lib/arrange.ts`, `hooks/useArrangement.ts`), canvas 860x290, hit rects per island.
- Follows Windows media sessions and VLC (web interface); shows synced/plain lyrics (LRCLIB), cover art, live equalizer.
- Island modes: hidden, compact (with clock), peek, expanded, lyrics, notice, setup panels.
- Full-screen lyrics window (Ctrl+Alt+V, island corner button, tray row): left-aligned column, brightness-only emphasis, click a line to seek.
- VLC extras: shuffle, repeat (off / all / one), VLC volume, "Up next" (tray switch to turn it off).
- Volume: mouse wheel over the island, hotkeys Ctrl+Alt+= / Ctrl+Alt+-, one-time "Scroll to change volume" hint.
- 8 themes (Default, Mint, Glossy, Vibrant, Rose, Midnight, Deep Ocean, Ember); cover colour via k-means in OKLab.
- Global hotkeys (Ctrl+Alt+ ...) for show/hide, pin, lyrics, media keys, timing, monitor, theme, quit (press twice).
- Lemmabase library (lyrics/covers per artist and title, plus hand-picked songs from tray > Fix this song), optional song saving via yt-dlp (tagged m4a), self-update check, tray with grouped menus.

## Delivered updates
14 tray regroup + hotkey hints, 15 themes, 16 updater fix + release workflow, 17 VLC shuffle/repeat/volume,
18 Up next + colour picker, 19 full-screen lyrics, 20 volume hint + hotkeys, 21 Up next switch + lyrics polish,
22 stricter lyrics/cover matching + "Fix this song" + tags in saved m4a.

## Verified here (Linux sandbox)
Frontend builds (`npm run build`), 299 Rust logic tests pass in a scratch crate (under `dbus-run-session`), rustfmt syntax check, browser screenshots with a fake Tauri bridge, Node tests for colour and scroll maths.

## Not verified (needs your Windows build)
Everything Windows-only, and behaviour on a real Linux desktop (the Linux app does compile and package in the sandbox since Update 47); also `IsPlaybackRateEnabled`, the asset protocol of Update 44, the `.deb` CI job): creating the full-screen window and its monitor placement, Esc focus, tray rows,
hotkey registration (`=` and `-` on your layout), volume hotkeys, island notice, installer/updater, real covers and lyrics,
the Fix this song form with the real LRCLIB and the tray row, and tagging a real yt-dlp m4a (tested on synthetic MP4 files only).
If a build fails, paste the compiler output.

## Working rules
Plan first, build after "GO"/"yo"; two features per update; one full zip each; never commit or push for you; `CLAUDE.md` in the repo holds the details.

## Next
1.0 (details in `CLAUDE.md` Queued). Each waits for `GO`. Open question: OK for the `http-range` crate behind Tauri's `protocol-asset` (Update 44).
