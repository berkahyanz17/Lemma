import { motion } from "motion/react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { useAccent } from "../hooks/useAccent";
import { rateOf } from "../lib/rate";
import { FullBackground } from "./FullBackground";
import { BackgroundSetup } from "./BackgroundSetup";
import { useArt } from "../hooks/useArt";
import { useLyricIndex, useLyrics } from "../hooks/useLyrics";
import { useMedia } from "../hooks/useMedia";
import { useSettings } from "../hooks/useSettings";
import { call, inTauri } from "../lib/bridge";
import { centreOffset, clampShift, emphasis, plainTarget } from "../lib/fullscroll";
import { appLabel, Art, Controls, Progress } from "./parts";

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

  const fetched = useLyrics(state.trackKey);
  const lyrics = settings.lyrics ? fetched : null;
  const { art, shown: artShown } = useArt(state, settings.covers, lyrics, settings.coverMode);
  const colours = useAccent(art);
  const synced = lyrics && !lyrics.plain ? lyrics : null;
  const plainLines = lyrics?.plain ? lyrics.lines.map((l) => l.text) : null;
  const idx = useLyricIndex(synced, state, receivedAt, settings.lyricsOffsetMs);
  const lines = synced?.lines ?? [];

  // The background settings panel (the gear): Esc closes it first, the window second.
  const [panel, setPanel] = useState(false);
  const panelRef = useRef(false);
  panelRef.current = panel;

  // Esc closes. The window is focused when it opens, so this works without a click first.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (panelRef.current) setPanel(false);
        else close();
      }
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

  // Plain lyrics: follow the song's progress, let go for a while after the wheel is used.
  const plainBox = useRef<HTMLDivElement>(null);
  const plainHold = useRef(0);
  useEffect(() => {
    if (!plainLines) return;
    const el = plainBox.current;
    if (el) el.scrollTop = 0;
    const move = () => {
      const box = plainBox.current;
      if (!box || performance.now() < plainHold.current) return;
      const pos = state.positionMs + (state.playing ? (performance.now() - receivedAt) * rateOf(state) : 0);
      box.scrollTo({ top: plainTarget(pos, state.durationMs, box.scrollHeight - box.clientHeight), behavior: "smooth" });
    };
    move();
    const t = window.setInterval(move, 1000);
    return () => window.clearInterval(t);
  }, [plainLines, state.positionMs, state.playing, state.durationMs, state.rate, receivedAt]);

  // Without lyrics the page is one centred stack (see .fl.bare).
  const bare = !synced && !plainLines;
  const [vh, setVh] = useState(window.innerHeight);
  useEffect(() => {
    const on = () => setVh(window.innerHeight);
    window.addEventListener("resize", on);
    return () => window.removeEventListener("resize", on);
  }, []);
  const note = settings.lyrics ? "No lyrics for this song" : "Lyrics are turned off";

  const seekToLine = (t: number) => media.seek(Math.max(0, t + settings.lyricsOffsetMs));

  const vlcModes =
    state.app === "VLC"
      ? { shuffle: state.shuffle, repeat: state.repeat, onShuffle: media.shuffle, onRepeat: media.repeat }
      : undefined;
  const style = colours
    ? ({ "--accent": colours.accent, "--accent-base": colours.base } as CSSProperties)
    : undefined;

  return (
    <div className={`fl${idle ? " idle" : ""}${bare ? " bare" : ""}`} style={style}>
      <FullBackground settings={settings} playing={state.playing} />
      <button type="button" className="fl-gear" onClick={() => setPanel((p) => !p)} aria-label="Background" title="Background (video or picture)">
        <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
          <path d="M4 6h16v12H4zM4 15l4-4 4 4 3-3 5 5M15.5 9.5h.01" />
        </svg>
      </button>
      {panel && <BackgroundSetup settings={settings} onClose={() => setPanel(false)} />}
      <button type="button" className="fl-close" onClick={close} aria-label="Close" title="Close (Esc)">
        <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden>
          <path d="M6 6l12 12M18 6L6 18" />
        </svg>
      </button>

      <motion.header className="fl-head" layout="position" transition={{ duration: 0.45, ease: [0.4, 0, 0.2, 1] }}>
        <Art src={artShown} size={bare ? Math.round(vh * 0.3) : 64} radius={bare ? 20 : 12} />
        <div className="fl-meta">
          <div className="fl-title">{state.title || "Nothing playing"}</div>
          <div className="fl-artist">{state.artist || state.album || ""}</div>
          <div className="fl-app">{state.active ? appLabel(state.app) : ""}</div>
          {bare && <div className="fl-note">{note}</div>}
        </div>
      </motion.header>

      <main
        className="fl-body"
        ref={box}
        onWheel={(e) => {
          if (plainLines) plainHold.current = performance.now() + RETURN_MS;
          onWheel(e);
        }}
      >
        {synced ? (
          <motion.div
            className="fl-list"
            ref={list}
            animate={{ y: base + shift }}
            transition={{ type: "spring", stiffness: 120, damping: 22, mass: 0.9 }}
          >
            {lines.map((line, i) => {
              const { opacity } = emphasis(idx < 0 ? i + 1 : i - idx);
              return (
                <button
                  type="button"
                  key={i}
                  className={i === idx ? "fl-line cur" : line.text ? "fl-line" : "fl-line gap"}
                  style={{ opacity }}
                  onClick={() => seekToLine(line.t)}
                  tabIndex={-1}
                >
                  {line.text || "♪"}
                </button>
              );
            })}
          </motion.div>
        ) : plainLines ? (
          <div className="fl-plain" ref={plainBox}>
            {plainLines.map((text, i) => (
              <div key={i} className={text ? "pl" : "pl gap"}>
                {text}
              </div>
            ))}
          </div>
        ) : null}
      </main>

      <motion.footer className="fl-foot" layout="position" transition={{ duration: 0.45, ease: [0.4, 0, 0.2, 1] }}>
        <Progress state={state} receivedAt={receivedAt} running onSeek={media.seek} />
        <Controls
          playing={state.playing}
          onPrev={media.prev}
          onToggle={media.toggle}
          onNext={media.next}
          vlc={vlcModes}
        />
      </motion.footer>
    </div>
  );
}
