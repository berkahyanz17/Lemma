# Lemma: current state (v0.21)

Windows "dynamic island" media overlay. Tauri 2 (Rust + WebView2), React 19 + TypeScript + Vite + Motion.
Repo: github.com/berkahyanz17/Lemma. CI publishes a release on every push to `main` (version = `VERSION` + run number).

## What it does
- Follows Windows media sessions and VLC (web interface); shows synced/plain lyrics (LRCLIB), cover art, live equalizer.
- Island modes: hidden, compact (with clock), peek, expanded, lyrics, notice, setup panels.
- Full-screen lyrics window (Ctrl+Alt+V, island corner button, tray row): left-aligned column, brightness-only emphasis, click a line to seek.
- VLC extras: shuffle, repeat (off / all / one), VLC volume, "Up next" (tray switch to turn it off).
- Volume: mouse wheel over the island, hotkeys Ctrl+Alt+= / Ctrl+Alt+-, one-time "Scroll to change volume" hint.
- 8 themes (Default, Mint, Glossy, Vibrant, Rose, Midnight, Deep Ocean, Ember); cover colour via k-means in OKLab.
- Global hotkeys (Ctrl+Alt+ ...) for show/hide, pin, lyrics, media keys, timing, monitor, theme, quit (press twice).
- Lemmabase library (lyrics/covers per artist and title), optional song saving via yt-dlp, self-update check, tray with grouped menus.

## Delivered updates
14 tray regroup + hotkey hints, 15 themes, 16 updater fix + release workflow, 17 VLC shuffle/repeat/volume,
18 Up next + colour picker, 19 full-screen lyrics, 20 volume hint + hotkeys, 21 Up next switch + lyrics polish.

## Verified here (Linux sandbox)
Frontend builds (`npm run build`), 157 Rust logic tests pass in a scratch crate, rustfmt syntax check, browser screenshots, Node tests for colour and scroll maths.

## Not verified (needs your Windows build)
Everything Windows/Tauri-only: creating the full-screen window and its monitor placement, Esc focus, tray rows,
hotkey registration (`=` and `-` on your layout), volume hotkeys, island notice, installer/updater, real covers and lyrics.
If a build fails, paste the compiler output.

## Working rules
Plan first, build after "GO"/"yo"; two features per update; one full zip each; never commit or push for you; `CLAUDE.md` in the repo holds the details.

## Next
Nothing queued. Send the next batch of features.
