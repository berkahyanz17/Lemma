import { motion } from "motion/react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { useAccent } from "../hooks/useAccent";
import { useCover } from "../hooks/useCover";
import { useLyricIndex, useLyrics } from "../hooks/useLyrics";
import { useMedia } from "../hooks/useMedia";
import { useSettings } from "../hooks/useSettings";
import { call, inTauri } from "../lib/bridge";
import { centreOffset, clampShift, emphasis } from "../lib/fullscroll";
import { appLabel, Art, Controls, PlainLyrics, Progress } from "./parts";

/** After this long without the wheel, hand-scrolled lyrics glide back to the current line. */
const RETURN_MS = 3000;
/** The cursor hides after this long without moving. */
const CURSOR_HIDE_MS = 3000;

function close() {
  if (inTauri) void call("close_full_lyrics");
  else window.close();
}

/** The full-screen lyrics page (window "lyrics", `index.html#lyrics`). */
export default function FullLyrics() {
  const media = useMedia();
  const { state, receivedAt } = media;
  const settings = useSettings();
  useEffect(() => {
    document.documentElement.dataset.theme = settings.theme;
  }, [settings.theme]);

  const webCover = useCover(state.trackKey);
  const art = state.art ?? (settings.covers ? webCover : null);
  const colours = useAccent(art);

  const fetched = useLyrics(state.trackKey);
  const lyrics = settings.lyrics ? fetched : null;
  const synced = lyrics && !lyrics.plain ? lyrics : null;
  const plainLines = lyrics?.plain ? lyrics.lines.map((l) => l.text) : null;
  const idx = useLyricIndex(synced, state, receivedAt, settings.lyricsOffsetMs);
  const lines = synced?.lines ?? [];

  // Esc closes. The window is focused when it opens, so this works without a click first.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Hide the cursor when it rests.
  const [idle, setIdle] = useState(false);
  useEffect(() => {
    let t = window.setTimeout(() => setIdle(true), CURSOR_HIDE_MS);
    const move = () => {
      setIdle(false);
      window.clearTimeout(t);
      t = window.setTimeout(() => setIdle(true), CURSOR_HIDE_MS);
    };
    window.addEventListener("mousemove", move);
    return () => {
      window.clearTimeout(t);
      window.removeEventListener("mousemove", move);
    };
  }, []);

  // Keep the current line in the middle: measure it, translate the list.
  const box = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [base, setBase] = useState(0);
  const [shift, setShift] = useState(0); // set by the wheel, returns to 0 by itself
  const returnTimer = useRef<number | undefined>(undefined);
  const measure = useCallback(() => {
    const b = box.current;
    const l = list.current;
    if (!b || !l) return;
    const el = l.children[Math.max(0, idx)] as HTMLElement | undefined;
    setBase(el ? centreOffset(b.clientHeight, el.offsetTop, el.offsetHeight) : 0);
  }, [idx]);
  useLayoutEffect(measure, [measure, lines.length]);
  useEffect(() => {
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, [measure]);
  useEffect(() => () => window.clearTimeout(returnTimer.current), []);

  const onWheel = (e: React.WheelEvent) => {
    if (!synced || !box.current || !list.current) return;
    setShift((s) => clampShift(s - e.deltaY, list.current!.scrollHeight, box.current!.clientHeight));
    window.clearTimeout(returnTimer.current);
    returnTimer.current = window.setTimeout(() => setShift(0), RETURN_MS);
  };

  const seekToLine = (t: number) => media.seek(Math.max(0, t + settings.lyricsOffsetMs));

  const vlcModes =
    state.app === "VLC"
      ? { shuffle: state.shuffle, repeat: state.repeat, onShuffle: media.shuffle, onRepeat: media.repeat }
      : undefined;
  const style = colours
    ? ({ "--accent": colours.accent, "--accent-base": colours.base } as CSSProperties)
    : undefined;

  return (
    <div className={idle ? "fl idle" : "fl"} style={style}>
      <button type="button" className="fl-close" onClick={close} aria-label="Close" title="Close (Esc)">
        <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden>
          <path d="M6 6l12 12M18 6L6 18" />
        </svg>
      </button>

      <header className="fl-head">
        <Art src={art} size={96} radius={18} />
        <div className="fl-meta">
          <div className="fl-title">{state.title || "Nothing playing"}</div>
          <div className="fl-artist">{state.artist || state.album || ""}</div>
          <div className="fl-app">{state.active ? appLabel(state.app) : ""}</div>
        </div>
      </header>

      <main className="fl-body" ref={box} onWheel={onWheel}>
        {synced ? (
          <motion.div
            className="fl-list"
            ref={list}
            animate={{ y: base + shift }}
            transition={{ type: "spring", stiffness: 120, damping: 22, mass: 0.9 }}
          >
            {lines.map((line, i) => {
              const { opacity, blur } = emphasis(idx < 0 ? i + 1 : i - idx);
              return (
                <button
                  type="button"
                  key={i}
                  className={i === idx ? "fl-line cur" : "fl-line"}
                  style={{ opacity, filter: blur ? `blur(${blur}px)` : undefined }}
                  onClick={() => seekToLine(line.t)}
                  tabIndex={-1}
                >
                  {line.text || "♪"}
                </button>
              );
            })}
          </motion.div>
        ) : plainLines ? (
          <div className="fl-plain">
            <PlainLyrics lines={plainLines} />
          </div>
        ) : (
          <div className="fl-empty">{settings.lyrics ? "No lyrics for this song" : "Lyrics are turned off"}</div>
        )}
      </main>

      <footer className="fl-foot">
        <Progress state={state} receivedAt={receivedAt} running onSeek={media.seek} />
        <Controls
          playing={state.playing}
          onPrev={media.prev}
          onToggle={media.toggle}
          onNext={media.next}
          vlc={vlcModes}
        />
      </footer>
    </div>
  );
}
