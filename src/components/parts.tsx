import { useEffect, useRef, useState, type MouseEvent, type WheelEvent } from "react";
import { motion } from "motion/react";
import { call } from "../lib/bridge";
import { useHotkeys, withKey } from "../hooks/useHotkeys";
import { subscribeBands } from "../lib/viz";
import type { MediaState } from "../lib/types";

/** Wheel notch size for seeking, and the shortest time between two seeks (trackpads fire a lot). */
const WHEEL_SEEK_MS = 5000;
const WHEEL_GAP_MS = 80;

export function fmt(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const ss = String(s).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

/** "Spotify.exe" -> "Spotify", "Microsoft.ZuneMusic_xyz!App" -> "ZuneMusic". */
export function appLabel(id: string): string {
  // Browser-installed web apps (YouTube Music as an app...) get an opaque id like "5WE5HL6CLOBETOPE53DF5KG3V4".
  const tail = id.split("!").pop() ?? id;
  const base =
    tail
      .replace(/\.exe$/i, "")
      .split(/[._]/)
      .filter(Boolean)
      .pop() ?? tail;
  if (/^[A-Z0-9]{16,}$/.test(base)) return "Web Media Player";
  return base.charAt(0).toUpperCase() + base.slice(1);
}

export function Art({ src, size, radius }: { src: string | null; size: number; radius: number }) {
  return (
    <div className="art" style={{ width: size, height: size, borderRadius: radius }}>
      {src ? (
        <img src={src} alt="" draggable={false} />
      ) : (
        <svg viewBox="0 0 24 24" width={size * 0.5} height={size * 0.5} fill="currentColor" aria-hidden>
          <path d="M9 17.5V6.6l9-1.9v10.8a2.5 2.5 0 1 1-1.5-2.3V7.4L10.5 8.6v8.9A2.5 2.5 0 1 1 9 17.5Z" />
        </svg>
      )}
    </div>
  );
}

interface LyricsBlockProps {
  /** Index of the current line; changes re-trigger the entrance animation. */
  idx: number;
  prev: string;
  cur: string;
  next: string;
}

/** Previous / current / next lyric line. An empty current line (instrumental gap) shows a note. */
export function LyricsBlock({ idx, prev, cur, next }: LyricsBlockProps) {
  return (
    <div className="lyrics">
      <div className="ly dim">{prev}</div>
      <motion.div
        key={idx}
        className="ly cur"
        initial={{ opacity: 0, y: 6 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ duration: 0.18 }}
      >
        {cur || "♪"}
      </motion.div>
      <div className="ly dim">{next}</div>
    </div>
  );
}

/** Lyrics without timing: the whole text, scrolled with the mouse wheel (the wheel does not change the volume here). */
export function PlainLyrics({ lines }: { lines: string[] }) {
  return (
    <div className="plain-lyrics">
      {lines.map((text, i) => (
        <div key={i} className={text ? "pl" : "pl gap"}>
          {text}
        </div>
      ))}
    </div>
  );
}

/** Decorative bars (not driven by real audio). */
/** No bar levels for this long and the equalizer goes back to its decorative animation. */
const LIVE_TIMEOUT_MS = 1500;
const BAR_MIN = 0.12;

/** Equalizer bars. Follows the real audio when levels arrive; otherwise (browser, capture off or
 *  failing) the bars keep a decorative CSS animation. Bar heights are set straight on the DOM so
 *  ~40 updates a second don't re-render React. */
export function Equalizer({ playing }: { playing: boolean }) {
  const bars = useRef<(HTMLElement | null)[]>([]);
  const [live, setLive] = useState(false);

  useEffect(() => {
    if (!playing) return;
    let timer: number | undefined;
    const off = subscribeBands((bands) => {
      bars.current.forEach((el, i) => {
        if (el) el.style.transform = `scaleY(${BAR_MIN + (1 - BAR_MIN) * (bands[i] ?? 0)})`;
      });
      setLive(true);
      window.clearTimeout(timer);
      timer = window.setTimeout(() => setLive(false), LIVE_TIMEOUT_MS);
    });
    return () => {
      off();
      window.clearTimeout(timer);
      setLive(false);
      bars.current.forEach((el) => el && (el.style.transform = ""));
    };
  }, [playing]);

  return (
    <div className={playing ? (live ? "eq on live" : "eq on") : "eq"} aria-hidden>
      {[0, 1, 2, 3].map((i) => (
        <i key={i} ref={(el) => void (bars.current[i] = el)} />
      ))}
    </div>
  );
}

export function PauseGlyph() {
  return (
    <svg className="glyph" viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden>
      <rect x="6" y="5" width="4" height="14" rx="1.2" />
      <rect x="14" y="5" width="4" height="14" rx="1.2" />
    </svg>
  );
}

interface ProgressProps {
  state: MediaState;
  receivedAt: number;
  /** Only animate while visible. */
  running: boolean;
  onSeek: (positionMs: number) => void;
}

export function Progress({ state, receivedAt, running, onSeek }: ProgressProps) {
  const fill = useRef<HTMLDivElement>(null);
  const label = useRef<HTMLSpanElement>(null);

  useEffect(() => {
    const paint = () => {
      const elapsed = state.playing ? performance.now() - receivedAt : 0;
      let pos = state.positionMs + elapsed;
      if (state.durationMs > 0) pos = Math.min(pos, state.durationMs);
      const frac = state.durationMs > 0 ? pos / state.durationMs : 0;
      if (fill.current) fill.current.style.transform = `scaleX(${frac})`;
      if (label.current) label.current.textContent = fmt(pos);
    };
    paint();
    if (!running || !state.playing) return;
    let raf = requestAnimationFrame(function loop() {
      paint();
      raf = requestAnimationFrame(loop);
    });
    return () => cancelAnimationFrame(raf);
  }, [state, receivedAt, running]);

  const seekable = state.durationMs > 0;
  const onClick = (e: MouseEvent<HTMLDivElement>) => {
    if (!seekable) return;
    const box = e.currentTarget.getBoundingClientRect();
    const frac = Math.min(1, Math.max(0, (e.clientX - box.left) / box.width));
    onSeek(Math.round(frac * state.durationMs));
  };

  // Wheel over the bar seeks (up = forward). Handled here so it doesn't also change the volume.
  const lastWheel = useRef(0);
  const onWheel = (e: WheelEvent<HTMLDivElement>) => {
    e.stopPropagation();
    const now = performance.now();
    if (!seekable || e.deltaY === 0 || now - lastWheel.current < WHEEL_GAP_MS) return;
    lastWheel.current = now;
    const elapsed = state.playing ? now - receivedAt : 0;
    const pos = Math.min(state.durationMs, state.positionMs + elapsed);
    const target = pos + (e.deltaY < 0 ? WHEEL_SEEK_MS : -WHEEL_SEEK_MS);
    onSeek(Math.round(Math.min(state.durationMs, Math.max(0, target))));
  };

  return (
    <div className="progress" onWheel={onWheel}>
      <div className={seekable ? "track seekable" : "track"} onClick={onClick}>
        <div className="bar">
          <div className="fill" ref={fill} />
        </div>
      </div>
      <div className="times">
        <span ref={label}>0:00</span>
        <span>{seekable ? fmt(state.durationMs) : "live"}</span>
      </div>
    </div>
  );
}

export interface Toggles {
  pinned: boolean;
  onPin: () => void;
  /** Whether lyrics are shown, or null when this track has none (no button then). */
  lyricsOn: boolean | null;
  onLyrics: () => void;
}

interface ControlsProps {
  toggles?: Toggles;
  playing: boolean;
  onPrev: () => void;
  onToggle: () => void;
  onNext: () => void;
}

export function Controls({ playing, onPrev, onToggle, onNext, toggles }: ControlsProps) {
  const keys = useHotkeys();
  return (
    <div className="controls">
      {toggles && (
        <button
          type="button"
          className={toggles.pinned ? "side left on" : "side left"}
          onClick={toggles.onPin}
          aria-label={toggles.pinned ? "Unpin" : "Pin open"}
          aria-pressed={toggles.pinned}
          title={withKey(toggles.pinned ? "Unpin" : "Keep open", keys.pin)}
        >
          <svg viewBox="0 0 24 24" width="17" height="17" fill="currentColor" aria-hidden>
            <path d="M14.5 3.5 20.5 9.5l-1.6 1.1-2.2-.4-3.4 3.4.5 3.6-1.3 1.3-3.2-3.2-4.6 4.6-1-1 4.6-4.6-3.2-3.2 1.3-1.3 3.6.5 3.4-3.4-.4-2.2Z" />
          </svg>
        </button>
      )}
      <button type="button" onClick={onPrev} aria-label="Previous" title={withKey("Previous", keys.prev)}>
        <svg viewBox="0 0 24 24" width="22" height="22" fill="currentColor" aria-hidden>
          <path d="M6 5h2v14H6zM20 5.5v13a.6.6 0 0 1-.95.48L10.4 13a1 1 0 0 1 0-1.64l8.65-6.34A.6.6 0 0 1 20 5.5Z" />
        </svg>
      </button>
      <button
        type="button"
        className="main"
        onClick={onToggle}
        aria-label={playing ? "Pause" : "Play"}
        title={withKey(playing ? "Pause" : "Play", keys.playPause)}
      >
        {playing ? (
          <svg viewBox="0 0 24 24" width="24" height="24" fill="currentColor" aria-hidden>
            <rect x="6" y="5" width="4" height="14" rx="1.2" />
            <rect x="14" y="5" width="4" height="14" rx="1.2" />
          </svg>
        ) : (
          <svg viewBox="0 0 24 24" width="24" height="24" fill="currentColor" aria-hidden>
            <path d="M8 5.7v12.6a.9.9 0 0 0 1.38.76l9.9-6.3a.9.9 0 0 0 0-1.52l-9.9-6.3A.9.9 0 0 0 8 5.7Z" />
          </svg>
        )}
      </button>
      <button type="button" onClick={onNext} aria-label="Next" title={withKey("Next", keys.next)}>
        <svg viewBox="0 0 24 24" width="22" height="22" fill="currentColor" aria-hidden>
          <path d="M16 5h2v14h-2zM4 5.5v13a.6.6 0 0 0 .95.48L13.6 13a1 1 0 0 0 0-1.64L4.95 5.02A.6.6 0 0 0 4 5.5Z" />
        </svg>
      </button>
      {toggles && toggles.lyricsOn !== null && (
        <button
          type="button"
          className={toggles.lyricsOn ? "side right on" : "side right"}
          onClick={toggles.onLyrics}
          aria-label={toggles.lyricsOn ? "Hide lyrics" : "Show lyrics"}
          aria-pressed={toggles.lyricsOn}
          title={withKey(toggles.lyricsOn ? "Hide lyrics" : "Show lyrics", keys.lyrics)}
        >
          <svg viewBox="0 0 24 24" width="17" height="17" fill="currentColor" aria-hidden>
            <path d="M4 5h16v2H4zM4 9.5h16v2H4zM4 14h10v2H4zM4 18.5h7v2H4z" />
          </svg>
        </button>
      )}
    </div>
  );
}

const CONFIRM_MS = 3000;

/** Small × that quits Lemma. The first click arms it ("Quit?"), a second click within 3 s quits. */
export function QuitButton() {
  const [armed, setArmed] = useState(false);
  const keys = useHotkeys();

  useEffect(() => {
    if (!armed) return;
    const t = window.setTimeout(() => setArmed(false), CONFIRM_MS);
    return () => window.clearTimeout(t);
  }, [armed]);

  return (
    <button
      type="button"
      className={armed ? "quit armed" : "quit"}
      onClick={() => (armed ? void call("quit_app") : setArmed(true))}
      aria-label={armed ? "Confirm quit" : "Quit Lemma"}
      title={withKey(armed ? "Click again to quit" : "Quit Lemma", keys.quit)}
    >
      {armed ? (
        "Quit?"
      ) : (
        <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round" aria-hidden>
          <path d="M6 6l12 12M18 6 6 18" />
        </svg>
      )}
    </button>
  );
}
