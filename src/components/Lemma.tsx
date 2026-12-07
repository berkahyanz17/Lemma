import { useCallback, useEffect, useRef, useState, type CSSProperties, type PointerEvent, type ReactNode, type WheelEvent } from "react";
import { motion } from "motion/react";
import { call, on } from "../lib/bridge";
import { hitRect, NO_HIT, SIZE, TOP, type Mode } from "../lib/layout";
import { appLabel, Art, Controls, upNextOf, type Toggles, Equalizer, LyricsBlock, PauseGlyph, PlainLyrics, Progress, QuitButton, FullLyricsButton } from "./parts";
import { usePersisted } from "../hooks/usePersisted";
import { useClock } from "../hooks/useClock";
import { useAccent } from "../hooks/useAccent";
import { useCover } from "../hooks/useCover";
import { useLyricIndex, useLyrics } from "../hooks/useLyrics";
import { useHotkeys } from "../hooks/useHotkeys";
import { useSettings } from "../hooks/useSettings";
import { useVlcLink } from "../hooks/useVlcLink";
import { LibrarySetup } from "./LibrarySetup";
import { VlcSetup } from "./VlcSetup";
import { useMedia, type MediaApi } from "../hooks/useMedia";
import type { LibraryInfo, VlcLink } from "../lib/types";

const SPRING = { type: "spring", stiffness: 420, damping: 34, mass: 0.8 } as const;
/** How long the pill pops open on a new track or play/pause change. */
const PEEK_MS = 3400;
/** A paused pill stays visible this long, then tucks away. */
const PAUSE_LINGER_MS = 6000;
/** Grace period before collapsing, so brushing the edge doesn't flicker. */
const LEAVE_DELAY_MS = 220;
/** How long the "VLC wants a password" hint stays up when it first appears. */
const NOTICE_MS = 7000;
/** How long the "press again to quit" hint stays; keep in sync with QUIT_CONFIRM in shell/overlay.rs. */
const QUIT_HINT_MS = 3000;
/** How long a message from the native side (update check result) stays. */
const MESSAGE_MS = 6000;

/** A short message shown in the notice view instead of the usual content. */
interface Flash {
  icon: string;
  title: string;
  detail: string;
  ms: number;
}
/** The volume hint: how long the cursor rests before it, and how long it stays. */
const HINT_REST_MS = 2000;
const HINT_MS = 2500;
/** Wheel units per volume step. */
const WHEEL_NOTCH = 100;

export default function Lemma() {
  const media = useMedia();
  const { state, receivedAt, toggle, next, prev, seek } = media;
  const [hover, setHover] = useState(false);
  const [peek, setPeek] = useState(false);
  const [idle, setIdle] = useState(false);
  // Both are remembered between runs.
  const [pinned, setPinned] = usePersisted("lemma.pinned", false);
  const [showLyrics, setShowLyrics] = usePersisted("lemma.showLyrics", true);
  const [setupOpen, setSetupOpen] = useState(false);
  const [setupKind, setSetupKind] = useState<"vlc" | "library">("vlc");
  const [notice, setNotice] = useState(false);
  // A short message: the quit hotkey was pressed once (Rust quits on a second press), or the native
  // side has news (the update check result).
  const [flash, setFlash] = useState<Flash | null>(null);
  const keys = useHotkeys();
  const keysRef = useRef(keys);
  keysRef.current = keys;
  const vlcLink = useVlcLink();
  const leaveTimer = useRef<number | undefined>(undefined);
  const wheelAcc = useRef(0);
  // After a wheel turn on VLC, the new volume is shown for a moment ("VLC volume 60%").
  const volumeWheelAt = useRef(0);
  const [volumeHint, setVolumeHint] = useState<number | null>(null);
  // "Scroll to change volume": shown once the cursor rests on the expanded island, until the wheel is used.
  const [scrollHint, setScrollHint] = useState(false);
  const hintTimers = useRef<number[]>([]);
  const hintShown = useRef(false); // already shown during this hover
  const wheeled = useRef(false);
  const clearHint = () => {
    hintTimers.current.forEach((t) => window.clearTimeout(t));
    hintTimers.current = [];
  };

  const setOver = useCallback((over: boolean) => {
    window.clearTimeout(leaveTimer.current);
    if (over) setHover(true);
    else leaveTimer.current = window.setTimeout(() => setHover(false), LEAVE_DELAY_MS);
  }, []);

  // The window is click-through, so the webview can't see the cursor on its own:
  // the native side tracks it and tells us when it is over the pill.
  useEffect(() => on<boolean>("lemma://over", setOver), [setOver]);

  // Hotkeys that change UI-side state (pin, lyrics on/off). Refs so the listener sees the latest values.
  const uiState = useRef({ pinned, showLyrics });
  uiState.current = { pinned, showLyrics };
  useEffect(
    () =>
      on<string>("lemma://hotkey", (action) => {
        if (action === "pin") setPinned(!uiState.current.pinned);
        else if (action === "lyrics") setShowLyrics(!uiState.current.showLyrics);
        else if (action === "quit-armed") {
          const key = keysRef.current.quit ?? "the quit key";
          setFlash({ icon: "?", title: "Quit Lemma?", detail: `Press ${key} again within 3 s`, ms: QUIT_HINT_MS });
        }
      }),
    [setPinned, setShowLyrics],
  );
  useEffect(
    () =>
      on<{ title: string; detail: string }>("lemma://message", (m) =>
        setFlash({ icon: "i", title: m.title, detail: m.detail, ms: MESSAGE_MS }),
      ),
    [],
  );
  useEffect(() => {
    if (!flash) return;
    const t = window.setTimeout(() => setFlash(null), flash.ms);
    return () => window.clearTimeout(t);
  }, [flash]);

  // The tray's "VLC setup..." item.
  useEffect(
    () =>
      on<string | null>("lemma://setup", (kind) => {
        setSetupKind(kind === "library" ? "library" : "vlc");
        setSetupOpen(true);
      }),
    [],
  );

  // First launch: ask where the library lives (once; skipping is remembered).
  useEffect(() => {
    let stale = false;
    void call<LibraryInfo>("library_get").then((i) => {
      if (stale || !i || i.asked) return;
      setSetupKind("library");
      setSetupOpen(true);
    });
    return () => {
      stale = true;
    };
  }, []);

  // The form types text, so the overlay must be allowed to take keyboard focus while it is open.
  useEffect(() => {
    if (!setupOpen) return;
    void call("set_focusable", { on: true });
    return () => void call("set_focusable", { on: false });
  }, [setupOpen]);

  // Say so once when VLC turns out to want another password (nothing else would show it).
  useEffect(() => {
    if (vlcLink !== "password") {
      setNotice(false);
      return;
    }
    setNotice(true);
    const t = window.setTimeout(() => setNotice(false), NOTICE_MS);
    return () => window.clearTimeout(t);
  }, [vlcLink]);

  const { active } = state;
  const peekKey = `${state.app}|${state.title}|${state.artist}`;

  // The player's own cover wins; the web one fills in when it has none.
  const settings = useSettings();
  // The theme is a data attribute on <html>: styles/themes.css does the rest.
  useEffect(() => {
    document.documentElement.dataset.theme = settings.theme;
  }, [settings.theme]);
  const webCover = useCover(state.trackKey);
  const art = state.art ?? (settings.covers ? webCover : null);
  const accent = useAccent(art);

  const fetched = useLyrics(state.trackKey);
  const available = settings.lyrics ? fetched : null;
  // Hidden lyrics behave as if there were none: no lyric block, no lyric line in the peek.
  const lyrics = showLyrics ? available : null;
  // Plain lyrics have no timing: they are a scrollable block and nothing follows the song.
  const synced = lyrics && !lyrics.plain ? lyrics : null;
  const plainLines = lyrics?.plain ? lyrics.lines.map((l) => l.text) : null;
  const lyricIdx = useLyricIndex(synced, state, receivedAt, settings.lyricsOffsetMs);
  const hasLyrics = lyrics !== null;
  const lines = synced?.lines ?? [];
  const curLyric = lyricIdx >= 0 ? lines[lyricIdx]?.text ?? "" : "";
  const prevLyric = lyricIdx > 0 ? lines[lyricIdx - 1]?.text ?? "" : "";
  const nextLyric = lines[lyricIdx + 1]?.text ?? "";

  // Pop open briefly on a new track or when play/pause flips.
  useEffect(() => {
    if (!active) return;
    setPeek(true);
    const t = window.setTimeout(() => setPeek(false), PEEK_MS);
    return () => window.clearTimeout(t);
  }, [active, peekKey, state.playing]);

  // Tuck away after lingering paused.
  useEffect(() => {
    if (!active || state.playing) {
      setIdle(false);
      return;
    }
    const t = window.setTimeout(() => setIdle(true), PAUSE_LINGER_MS);
    return () => window.clearTimeout(t);
  }, [active, state.playing]);

  // In click-through mode hovering only fades the island; it never opens it (you can't click it anyway).
  const hovering = hover && !settings.clickThrough;
  const clock = useClock(settings.clock);

  const mode: Mode = flash
    ? "notice"
    : setupOpen
    ? "setup"
    : notice && !(active && (hovering || pinned))
      ? "notice"
      : !active
        ? "hidden"
        : hovering || pinned
          ? hasLyrics
            ? "lyrics"
            : "expanded"
          : peek
            ? "peek"
            : idle
              ? "hidden"
              : "compact";

  const modeRef = useRef(mode);
  modeRef.current = mode;
  const armHint = (e: PointerEvent<HTMLDivElement>) => {
    clearHint();
    setScrollHint(false);
    if (settings.volumeHintSeen || wheeled.current || hintShown.current) return;
    if (modeRef.current !== "expanded" && modeRef.current !== "lyrics") return;
    // Not on a button, the progress bar or scrollable plain lyrics: the wheel does something else there.
    if ((e.target as HTMLElement).closest?.("button, .progress, .plain-lyrics")) return;
    hintTimers.current.push(
      window.setTimeout(() => {
        hintShown.current = true;
        setScrollHint(true);
        hintTimers.current.push(window.setTimeout(() => setScrollHint(false), HINT_MS));
      }, HINT_REST_MS),
    );
  };
  useEffect(() => clearHint, []);

  // Tell the native side where the pill is going to be.
  useEffect(() => {
    const shown = active || mode === "setup" || mode === "notice";
    void call("set_hit_rect", { ...(shown ? hitRect(mode) : NO_HIT) });
  }, [mode, active]);

  // Wheel over the island (not the progress bar, which seeks) changes the system volume.
  // One mouse notch is 100 units; smooth trackpad scrolling adds up to the same.
  const onWheel = (e: WheelEvent<HTMLDivElement>) => {
    if (mode !== "expanded" && mode !== "lyrics") return;
    // Over plain lyrics the wheel scrolls the text instead.
    if ((e.target as HTMLElement).closest?.(".plain-lyrics")) return;
    if (!wheeled.current) {
      wheeled.current = true;
      clearHint();
      setScrollHint(false);
      if (!settings.volumeHintSeen) void call("volume_hint_done");
    }
    wheelAcc.current += e.deltaY;
    const notches = Math.trunc(wheelAcc.current / WHEEL_NOTCH);
    if (notches === 0) return;
    wheelAcc.current -= notches * WHEEL_NOTCH;
    // Wheel up = volume up. VLC's own volume while VLC is the player, the Windows volume otherwise.
    if (isVlc) {
      volumeWheelAt.current = performance.now();
      media.volume(-notches);
    } else {
      void call("volume_step", { steps: -notches });
    }
  };

  // Ask the native side for live audio levels only while they can be seen.
  const wantViz = settings.visualizer && state.playing && mode !== "hidden" && mode !== "setup" && mode !== "notice";
  useEffect(() => {
    void call("set_viz", { on: wantViz });
    return () => void call("set_viz", { on: false });
  }, [wantViz]);

  const s = SIZE[mode];
  const hidden = mode === "hidden";

  const openSetup = () => {
    setSetupKind("vlc");
    setSetupOpen(true);
  };
  const status = state.playing ? <Equalizer playing /> : <PauseGlyph />;
  const controls = { toggle, next, prev, seek };
  // The player's own volume exists for VLC only.
  const isVlc = state.app === "VLC";
  useEffect(() => {
    if (!isVlc || performance.now() - volumeWheelAt.current > 1500) return;
    setVolumeHint(state.volume);
    const t = window.setTimeout(() => setVolumeHint(null), 1200);
    return () => window.clearTimeout(t);
  }, [state.volume, isVlc]);
  const toggles = {
    pinned,
    onPin: () => setPinned(!pinned),
    // Only offered when this track has lyrics.
    lyricsOn: available ? showLyrics : null,
    onLyrics: () => setShowLyrics(!showLyrics),
  };

  return (
    <div
      className="stage"
      style={{ paddingTop: TOP, ...(accent ? ({ "--accent": accent.accent, "--accent-base": accent.base } as CSSProperties) : null) }} onContextMenu={(e) => e.preventDefault()}
    >
      <motion.div
        className="pill"
        initial={false}
        animate={{
          width: s.w,
          height: s.h,
          borderRadius: s.r,
          opacity: hidden ? 0 : settings.clickThrough && hover ? 0.5 : 1,
          y: hidden ? -8 : 0,
        }}
        transition={{ default: SPRING, opacity: { duration: 0.2 } }}
        onPointerEnter={() => setOver(true)}
        onPointerMove={armHint}
        onPointerLeave={() => {
          setOver(false);
          clearHint();
          setScrollHint(false);
          hintShown.current = false;
        }}
        onWheel={onWheel}
      >
        {volumeHint === null && scrollHint && (
          <div className="vol-hint" role="status">
            Scroll to change volume
          </div>
        )}
        {volumeHint !== null && (
          <div className="vol-hint" role="status">
            VLC volume {volumeHint}%
          </div>
        )}
        <Layer show={mode === "compact"} w={SIZE.compact.w} h={SIZE.compact.h}>
          <div className="row compact">
            <Art src={art} size={24} radius={8} />
            {settings.clock && <span className="clock">{clock}</span>}
            {status}
          </div>
        </Layer>

        <Layer show={mode === "peek"} w={SIZE.peek.w} h={SIZE.peek.h}>
          <div className="row peek">
            <Art src={art} size={46} radius={14} />
            <div className="meta">
              <div className="title">{state.title || "Unknown title"}</div>
              {curLyric ? (
                <div className="artist lyric">{curLyric}</div>
              ) : (
                <div className="artist">{state.artist || appLabel(state.app)}</div>
              )}
            </div>
            {status}
          </div>
        </Layer>

        <Layer show={mode === "expanded"} w={SIZE.expanded.w} h={SIZE.expanded.h}>
          <Expanded media={media} controls={controls} running={mode === "expanded"} art={art} toggles={toggles} vlcLink={vlcLink} onSetup={openSetup} showUpNext={settings.upNext} />
        </Layer>

        <Layer show={mode === "lyrics"} w={SIZE.lyrics.w} h={SIZE.lyrics.h}>
          <Expanded
            media={media}
            controls={controls}
            running={mode === "lyrics"}
            art={art}
            toggles={toggles}
            vlcLink={vlcLink}
            onSetup={openSetup}
            showUpNext={settings.upNext}
            lyrics={
              plainLines ? (
                <PlainLyrics key={state.trackKey} lines={plainLines} />
              ) : (
                <LyricsBlock idx={lyricIdx} prev={prevLyric} cur={curLyric} next={nextLyric} />
              )
            }
          />
        </Layer>

        <Layer show={mode === "notice"} w={SIZE.notice.w} h={SIZE.notice.h}>
          {flash ? (
            <div className="row peek notice flash-row">
              <div className="notice-icon" aria-hidden>
                {flash.icon}
              </div>
              <div className="meta">
                <div className="title">{flash.title}</div>
                <div className="artist">{flash.detail}</div>
              </div>
            </div>
          ) : (
            <button type="button" className="row peek notice" onClick={openSetup}>
              <div className="notice-icon" aria-hidden>
                !
              </div>
              <div className="meta">
                <div className="title">VLC needs its password</div>
                <div className="artist">Click to set it up</div>
              </div>
            </button>
          )}
        </Layer>

        <Layer show={mode === "setup"} w={SIZE.setup.w} h={SIZE.setup.h}>
          {setupOpen && setupKind === "library" ? <LibrarySetup onClose={() => setSetupOpen(false)} /> : null}
          {setupOpen && setupKind === "vlc" ? <VlcSetup link={vlcLink} onClose={() => setSetupOpen(false)} /> : null}
        </Layer>
      </motion.div>
    </div>
  );
}

interface ExpandedProps {
  media: MediaApi;
  controls: Pick<MediaApi, "toggle" | "next" | "prev" | "seek">;
  running: boolean;
  /** Cover to show: the player's own, else the one fetched from the web. */
  art: string | null;
  toggles: Toggles;
  /** VLC's web interface wants another password: the player chip becomes a link to the setup form. */
  vlcLink: VlcLink;
  onSetup: () => void;
  /** The "Up next" setting (tray). */
  showUpNext: boolean;
  /** Lyric lines, shown between the track info and the progress bar. */
  lyrics?: ReactNode;
}

function Expanded({ media, controls, running, art, toggles, vlcLink, onSetup, showUpNext, lyrics }: ExpandedProps) {
  const { receivedAt } = media;
  const state = showUpNext ? media.state : { ...media.state, upNext: [] };
  // Shuffle and repeat exist for VLC only.
  const vlcModes =
    state.app === "VLC"
      ? { shuffle: state.shuffle, repeat: state.repeat, onShuffle: media.shuffle, onRepeat: media.repeat }
      : undefined;
  return (
    <div className="exp">
      <div className="exp-top">
        <Art src={art} size={64} radius={14} />
        <div className="meta">
          <div className="title big">{state.title || "Unknown title"}</div>
          <div className="artist">{state.artist || state.album || "Unknown artist"}</div>
          {vlcLink === "password" ? (
            <button type="button" className="app switch warn" onClick={onSetup} title="VLC is running but rejected the password: click to set it">
              {appLabel(state.app)} · VLC password?
            </button>
          ) : state.sources > 1 ? (
            <button
              type="button"
              className="app switch"
              onClick={media.switchSource}
              title="Two players are available: click to show the other one"
            >
              {appLabel(state.app)}
              <svg viewBox="0 0 24 24" width="11" height="11" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
                <path d="M7 4 3 8l4 4M3 8h14M17 20l4-4-4-4M21 16H7" />
              </svg>
            </button>
          ) : (
            <div className="app">{appLabel(state.app)}</div>
          )}
        </div>
        <div className="exp-side">
          <div className="exp-actions">
            <FullLyricsButton />
            <QuitButton />
          </div>
          <Equalizer playing={state.playing} />
        </div>
      </div>
      {lyrics}
      <Progress state={state} receivedAt={receivedAt} running={running} onSeek={controls.seek} onNext={controls.next} />
      <Controls
        playing={state.playing}
        onPrev={controls.prev}
        onToggle={controls.toggle}
        onNext={controls.next}
        toggles={toggles}
        vlc={vlcModes}
        upNext={upNextOf(state)}
      />
    </div>
  );
}

/**
 * One view of the pill. Every view has a fixed size and is centred inside the
 * (clipped) pill, so the pill's resize reveals content instead of reflowing it.
 */
function Layer({ show, w, h, children }: { show: boolean; w: number; h: number; children: ReactNode }) {
  return (
    <motion.div
      className="layer"
      style={{ width: w, height: h, pointerEvents: show ? "auto" : "none" }}
      initial={false}
      animate={{ opacity: show ? 1 : 0, scale: show ? 1 : 0.96 }}
      transition={{ duration: show ? 0.2 : 0.1, delay: show ? 0.08 : 0 }}
      aria-hidden={!show}
    >
      {children}
    </motion.div>
  );
}
