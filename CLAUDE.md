# CLAUDE.md: Lemma

Read this first in every new session. It says what the project is, how the owner wants to work, and how to verify changes.

## What Lemma is

A Windows "dynamic island" media overlay (a pill at the top centre of the screen). Tauri 2 (Rust + WebView2) with a React 19 + TypeScript + Vite + Motion frontend. It follows the Windows media session (GSMTC) and VLC (Lua HTTP interface), and shows synced lyrics (LRCLIB), web cover art, an equalizer (WASAPI loopback), and many small extras. It was called **Island** before: the old name survives only in a few migration paths (`%APPDATA%\island` folder, the "Island" Run key, `ISLAND_VLC_PASSWORD`).

The owner is Berkah ("Admin"), an ITB mechanical/aerospace student who writes Go, Python and JS/TS. He prefers **stdlib-only, minimal-dependency** solutions and **direct, concise** answers.

## Working rules (the owner's, follow them)

1. **Do nothing until he says `GO`.** He sends feature requests in batches. First reply with a short plan and any questions that change what gets built. Start only after `GO`. (Exception: housekeeping he explicitly asked for, like this file.)
2. **Two features per update**, in the order he lists them. Each update is **one full zip of the whole project**, so nothing is missing if a session runs out of tokens:
   `cd <parent> && zip -rq lemma.zip <project-dir> -x '<project-dir>/node_modules/*' '<project-dir>/dist/*' '<project-dir>/src-tauri/target/*'`, then send it with SendUserFile. The zip must include this file.
3. Confirm designs that change behaviour or add a dependency **before** building (he asked for this explicitly for global hotkeys).
4. After each update, say plainly what was **not** run: all Windows/Tauri-only code is uncompiled in the sandbox (see Verification).
5. Keep answers short. No recaps of steps. Lead with what changed and what he must do.
6. Persistent memory for him lives in the memory tools (`/areas/island-player.md`); keep it current after each delivered update.

## Roadmap (agreed order, 2 per update; decisions confirmed by the owner)

- **Update 6 (delivered):** (a) lyrics fix: local store first, retry a failed fetch for the current track with back-off, and prefetch the next few VLC playlist tracks by default; a tray helper "prefetch whole library" (slow background fetch of lyrics and covers for the full VLC playlist, for offline use) is opt-in. (b) **Lemmabase**: library root asked on first launch (native folder picker via PowerShell, no new crate), changeable in the tray ("Library folder..."); creates `<root>\Lemmabase\lyrics\` and `\covers\`, named by artist and title. Keep reading existing beside-file `.lrc`/covers; no import step (the owner did not ask for one).
- **Update 7 (delivered):** (a) Spotify and YouTube Music lyrics through the same lookup (they appear in GSMTC), saved to Lemmabase; cover stays the player's own. (b) optional auto-download of the playing song into `<root>\Downloaded\`, tray toggle, off by default. **yt-dlp** (external exe that Lemma downloads itself into `%APPDATA%\lemma\tools`), YouTube search matched by duration, starts after about 20 s of playback, skips songs already downloaded, **m4a native audio, no ffmpeg**. Note to owner: it saves YouTube's audio (not Spotify's file) and breaches YouTube terms, personal use only.
- **Update 8 (delivered):** (a) subtitles for non-music video sources (YouTube etc.): find the video by title and length with yt-dlp, fetch `.vtt`/`.srt`, cache in `%APPDATA%\lemma\subtitles\` (never in Lemmabase); language order **English, then Indonesian, then the video's own**. (b) app icon (dark rounded square, lemon-slice mark, full `.ico`/`.png` set).
- **Update 9 (delivered, hotkeys only):** global hotkeys through Win32 `RegisterHotKey` (no plugin; `hotkeys.rs` pure, `hotkeyrun.rs` thread with a `GetMessageW` loop, `win32::register_hotkey/next_hotkey`). All Ctrl+Alt+: **L** show/hide, **P** pin, **Y** lyrics on/off (these two are UI state, sent as event `lemma://hotkey`), **C** click-through, **[** earlier, **]** later, **0** reset timing, **M** monitor, **A** position, **S** save songs, **R** retry lyrics and cover. Overridable via `"hotkeys"` in `config.json` (read at start). Tray items and hotkeys share `overlay::run_action`.
- **Update 11 (delivered):** plain-text lyrics fallback. `lrc::Api` keeps the first `plainLyrics` seen (right length) while looking for synced ones; `fetch_any` returns `Fetch::Plain` only if no reading found synced lyrics. `Resolver.plain` flag; saved as `<store or cache>\Artist - Title.txt` (never beside the music), read back before the network. Payload has `plain: bool`; UI `PlainLyrics` block, wheel over `.plain-lyrics` scrolls instead of volume.
- **Update 12 (delivered):** media hotkeys **Ctrl+Alt+K** play/pause, **J** previous, **L** next (`Action::PlayPause/Prev/Next`, handled in `overlay::run_action` through `MediaHandle::send`, now `pub`). **Show/hide moved from L to H** (owner chose this). A config that still has `showHide: Ctrl+Alt+L` keeps it and Next is skipped with a `hotkeys.log` line.
- **Update 10 (delivered):** (a) **clock in the minimized (compact) pill**, from JS `Date` in the Windows locale, tray toggle. (b) **click-through mode**, tray toggle (`"clickThrough"` in `config.json`, off by default): the whole pill ignores the mouse (`set_ignore_cursor_events(true)` stays on), and while the cursor is over the pill the UI fades to 50% opacity. This is *different from hiding*. **Evaluation: the two do not conflict.** A click-through window gets no mouse events, so CSS `:hover` cannot work, but `overlay.rs` already polls the cursor, compares it with the pill's hit rect and emits `lemma://over` (the webview cannot see the cursor while click-through). Click-through mode only forces `ignoring = true` and the UI maps `over` to 50% opacity. So it stays **one feature**; split it only if polling proves too laggy on the owner's machine. Trade-offs to keep: controls cannot be clicked in this mode, so the tray (and the Update 9 hotkeys, suggest Ctrl+Alt+C) is the only way out; turn the mode off automatically while a setup panel (VLC/Library) is open. **Decided by the owner:** clock follows Windows 12/24 h, shows only while something is playing (compact pill), on by default (tray toggle, `"clock"` key). Update 10 goes before Update 9. Add Ctrl+Alt+C (click-through toggle) to the Update 9 hotkey proposal.

## Layout

- `src/`: frontend. `Lemma.tsx` is the state machine (hidden, compact, peek, expanded, lyrics, notice, setup). The `setup` mode shows `VlcSetup` or `LibrarySetup` (event `lemma://setup` with payload "vlc" or "library"). `parts.tsx` controls, progress, equalizer. `use*.ts` hooks (media, lyrics, cover, settings, accent, VLC link). `bridge.ts` wraps Tauri `invoke`/`listen` and falls back to a browser demo. `layout.ts` pill sizes per mode. `styles.css` all styling.
- `src-tauri/src/`: Rust.
  - Media: `media.rs` (400 ms poll thread, source choice, emits `media://state`), `gsmtc.rs` (Windows session reader), `vlc.rs` (VLC HTTP client, `Link` status), `demo.rs` (non-Windows stand-in), `model.rs` (`MediaState`, `choose_source`, atomics).
  - Lyrics: `lrc.rs` (LRCLIB queries, parsing, local `.lrc` handling), `lyrics.rs` (worker). Covers: `cover.rs` (iTunes, MusicBrainz + Cover Art Archive; save beside file or cache), `coverwork.rs` (worker).
  - Library: `library.rs` (Lemmabase paths, `validate_root`, `ensure`, pure), `librarycmd.rs` (commands `library_get`, `library_set`, `pick_folder`), `schedule.rs` (worker queue: current track first, back-off retries, background "warm" lookups; pure). Lyrics/cover lookup order: Lemmabase, beside the file, old cache, web.
  - Streaming: `kind.rs` (is it a Spotify/YouTube Music song), `download.rs` (20 s trigger), `ytdlp.rs` (yt-dlp args, naming, checksum install, runner; pure enough to test with stubs), `sha256.rs`, `downloadrun.rs` (worker, tray tooltip, `downloads.log`). Output goes to `<root>\Downloaded`, never into Lemmabase.
  - Subtitles: `subs.rs` (VTT/SRT parser, language rank en > id > own, pure), `subsrun.rs` (worker; publishes through `lyrics::publish_if_free`, so the UI treats subtitles as lyrics), `kind::subtitle_candidate`, `ytdlp::fetch_subs`. `downloadrun::ensure_tool` is the shared yt-dlp bootstrap. Cache: `%APPDATA%\lemma\subtitles`.
  - Library batch: `batch.rs` (also `upcoming`, the next playlist tracks), `batchrun.rs`. Equalizer: `viz.rs` (FFT, pure), `wasapi.rs` (capture), `vizrun.rs`. Updates: `updater.rs` (pure), `updaterun.rs`.
  - Shell: `overlay.rs` (window placement, tray, commands; the watcher thread decides click-through with `model::ignore_mouse` and emits `lemma://over`), `win32.rs` (SendInput, focus, fullscreen), `startup.rs` (single instance, autostart, open folder/url, PowerShell folder picker), `settings.rs` (live config), `paths.rs` (data dir + migration), `crash.rs` (`crash.log`, panic hook).
- Data: `%APPDATA%\lemma\config.json` (keys: vlcPort, vlcPassword, lyrics, covers, visualizer, lyricsOffsetMs, monitor, align, updateRepo, libraryRoot, libraryAsked, downloads, subtitles, clock, clickThrough, hotkeys), plus caches and `crash.log`. `settings::save_patch` merges, `null` removes, writes atomically.
- Workers run on named threads wrapped in `catch_unwind`. Never set `panic = "abort"`.

## Conventions

- **Dependencies:** `ureq = "3"` is the only added Rust crate besides Tauri, serde, serde_json, base64 and `windows`. Everything else is std; HTTP is tested against `TcpListener` mock servers. Ask before adding a crate or a bundled tool.
- Put pure logic in modules that compile and test without Windows (so the scratch crate can run them). Keep Tauri/Windows glue thin.
- Never overwrite a user's existing file (lyrics `.lrc`, covers): use `create_new`.
- Network etiquette is part of the design: LRCLIB multi-reading queries, iTunes about 20 requests/min, MusicBrainz 1 request/s with a User-Agent. Deezer is excluded (terms forbid storing images).
- Tray and UI strings are short and plain. Say "Lemma", not "Island".

Status: Updates 7 and 8 compiled and built on the owner's Windows machine (his `npm run tauri build` finished); the YouTube/yt-dlp behaviour is still unverified.

## Verification (what can and cannot be checked here)

The sandbox is Linux. It **cannot compile or run** `gsmtc.rs`, `wasapi.rs`, `win32.rs`, tray code, installer launch, or the CI workflow. The owner builds with `npm run tauri build` on Windows and pastes compiler errors back; fix those first.

Lesson learned: the `windows` crate hides methods behind feature flags (e.g. `IMMDevice::Activate` needs `Win32_System_Com_StructuredStorage` **and** `Win32_System_Variant`). When writing Windows API calls, check the exact signature and `#[cfg(feature…)]` gates in the crate source (download `windows-0.61.3.crate` from static.crates.io) instead of guessing.

What can be checked:
1. **Rust logic:** make a scratch crate (outside the project, in the scratchpad) with deps `serde`, `serde_json`, `base64`, `ureq = "3"`, whose `lib.rs` includes the pure modules via `#[path = ".../src-tauri/src/<mod>.rs"] pub mod <mod>;` (paths, model, vlc, lrc, demo, cover, startup, settings, batch, viz, updater, library, schedule, kind, sha256, ytdlp, download, subs, hotkeys, plus any new pure module). Run `TMPDIR=<scratchpad>/tmp cargo test --offline`. Currently 147 tests pass.
2. **Rust syntax of the rest:** `rustfmt --edition 2021 --check src-tauri/src/<file>.rs` and look for `error` lines only (style diffs are fine).
3. **Frontend:** `npm run build` (runs `tsc --noEmit`), then `npx vite preview --port 4173` and drive it with Playwright from outside the project (`NODE_PATH=$(npm root -g)`). For native-path behaviour, inject a fake `window.__TAURI_INTERNALS__` (`invoke`, `transformCallback`) and `__TAURI_EVENT_PLUGIN_INTERNALS__` before load, and fire events through the registered callbacks. Select inside `.layer[aria-hidden=false]` (hidden layers duplicate controls).
4. The sandbox cannot reach lrclib, iTunes, MusicBrainz, GitHub APIs or YouTube. Test HTTP code against mock servers.

## Known risk spots (uncompiled Windows code)

click-through behaviour of the watcher in `overlay.rs` (`set_ignore_cursor_events` always on, hover only via polling), `hotkeyrun.rs` and the `RegisterHotKey`/`GetMessageW` helpers in `win32.rs`, `overlay::run_action`/`TrayHandles`, `wasapi.rs`, tray construction in `overlay.rs` (Submenu, CheckMenuItem, `set_text`, `tray_by_id`), `win32.rs` SendInput and focus toggling, `updaterun.rs`, `batchrun.rs` and `downloadrun.rs` and `subsrun.rs` thread/closure types, the `exec` process handling in `ytdlp.rs` on Windows (CREATE_NO_WINDOW), and everything yt-dlp does against real YouTube (never run here), installer launch and Run-key writes.

## Delivery checklist

1. Build the frontend and run the scratch tests; rustfmt-check all Rust files.
2. Update `README.md` (features, tray items, config keys) and this file if workflow or layout changed.
3. Zip the whole project as above (check `unzip -l` that new files and `CLAUDE.md` are inside) and send it with a one-line caption.
4. Tell the owner what is new, what he must set up, and what stays untested. Update memory.
