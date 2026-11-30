import { useCallback, useEffect, useRef, useState, type CSSProperties, type ReactNode, type WheelEvent } from "react";
import { motion } from "motion/react";
import { call, on } from "./bridge";
import { hitRect, NO_HIT, SIZE, TOP, type Mode } from "./layout";
import { appLabel, Art, Controls, type Toggles, Equalizer, LyricsBlock, PauseGlyph, Progress, QuitButton } from "./parts";
import { usePersisted } from "./usePersisted";
import { useAccent } from "./useAccent";
import { useCover } from "./useCover";
import { useLyricIndex, useLyrics } from "./useLyrics";
import { useSettings } from "./useSettings";
import { useMedia, type MediaApi } from "./useMedia";

const SPRING = { type: "spring", stiffness: 420, damping: 34, mass: 0.8 } as const;
/** How long the pill pops open on a new track or play/pause change. */
const PEEK_MS = 3400;
/** A paused pill stays visible this long, then tucks away. */
const PAUSE_LINGER_MS = 6000;
/** Grace period before collapsing, so brushing the edge doesn't flicker. */
const LEAVE_DELAY_MS = 220;
/** Wheel units per volume step. */
const WHEEL_NOTCH = 100;

export default function Island() {
  const media = useMedia();
  const { state, receivedAt, toggle, next, prev, seek } = media;
  const [hover, setHover] = useState(false);
  const [peek, setPeek] = useState(false);
  const [idle, setIdle] = useState(false);
  // Both are remembered between runs.
  const [pinned, setPinned] = usePersisted("island.pinned", false);
  const [showLyrics, setShowLyrics] = usePersisted("island.showLyrics", true);
  const leaveTimer = useRef<number | undefined>(undefined);
  const wheelAcc = useRef(0);

  const setOver = useCallback((over: boolean) => {
    window.clearTimeout(leaveTimer.current);
    if (over) setHover(true);
    else leaveTimer.current = window.setTimeout(() => setHover(false), LEAVE_DELAY_MS);
  }, []);

  // The window is click-through, so the webview can't see the cursor on its own:
  // the native side tracks it and tells us when it is over the pill.
  useEffect(() => on<boolean>("island://over", setOver), [setOver]);

  const { active } = state;
  const peekKey = `${state.app}|${state.title}|${state.artist}`;

  // The player's own cover wins; the web one fills in when it has none.
  const settings = useSettings();
  const webCover = useCover(state.trackKey);
  const art = state.art ?? (settings.covers ? webCover : null);
  const accent = useAccent(art);

  const fetched = useLyrics(state.trackKey);
  const available = settings.lyrics ? fetched : null;
  // Hidden lyrics behave as if there were none: no lyric block, no lyric line in the peek.
  const lyrics = showLyrics ? available : null;
  const lyricIdx = useLyricIndex(lyrics, state, receivedAt, settings.lyricsOffsetMs);
  const hasLyrics = lyrics !== null;
  const lines = lyrics?.lines ?? [];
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

  const mode: Mode = !active
    ? "hidden"
    : hover || pinned
      ? hasLyrics
        ? "lyrics"
        : "expanded"
      : peek
        ? "peek"
        : idle
          ? "hidden"
          : "compact";

  // Tell the native side where the pill is going to be.
  useEffect(() => {
    void call("set_hit_rect", { ...(active ? hitRect(mode) : NO_HIT) });
  }, [mode, active]);

  // Wheel over the island (not the progress bar, which seeks) changes the system volume.
  // One mouse notch is 100 units; smooth trackpad scrolling adds up to the same.
  const onWheel = (e: WheelEvent<HTMLDivElement>) => {
    if (mode !== "expanded" && mode !== "lyrics") return;
    wheelAcc.current += e.deltaY;
    const notches = Math.trunc(wheelAcc.current / WHEEL_NOTCH);
    if (notches === 0) return;
    wheelAcc.current -= notches * WHEEL_NOTCH;
    void call("volume_step", { steps: -notches }); // wheel up = volume up
  };

  const s = SIZE[mode];
  const hidden = mode === "hidden";

  const status = state.playing ? <Equalizer playing /> : <PauseGlyph />;
  const controls = { toggle, next, prev, seek };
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
      style={{ paddingTop: TOP, ...(accent ? ({ "--accent": accent } as CSSProperties) : null) }} onContextMenu={(e) => e.preventDefault()}
    >
      <motion.div
        className="pill"
        initial={false}
        animate={{
          width: s.w,
          height: s.h,
          borderRadius: s.r,
          opacity: hidden ? 0 : 1,
          y: hidden ? -8 : 0,
        }}
        transition={{ default: SPRING, opacity: { duration: 0.2 } }}
        onPointerEnter={() => setOver(true)}
        onPointerLeave={() => setOver(false)}
        onWheel={onWheel}
      >
        <Layer show={mode === "compact"} w={SIZE.compact.w} h={SIZE.compact.h}>
          <div className="row compact">
            <Art src={art} size={24} radius={8} />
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
          <Expanded media={media} controls={controls} running={mode === "expanded"} art={art} toggles={toggles} />
        </Layer>

        <Layer show={mode === "lyrics"} w={SIZE.lyrics.w} h={SIZE.lyrics.h}>
          <Expanded
            media={media}
            controls={controls}
            running={mode === "lyrics"}
            art={art}
            toggles={toggles}
            lyrics={<LyricsBlock idx={lyricIdx} prev={prevLyric} cur={curLyric} next={nextLyric} />}
          />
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
  /** Lyric lines, shown between the track info and the progress bar. */
  lyrics?: ReactNode;
}

function Expanded({ media, controls, running, art, toggles, lyrics }: ExpandedProps) {
  const { state, receivedAt } = media;
  return (
    <div className="exp">
      <div className="exp-top">
        <Art src={art} size={64} radius={14} />
        <div className="meta">
          <div className="title big">{state.title || "Unknown title"}</div>
          <div className="artist">{state.artist || state.album || "Unknown artist"}</div>
          <div className="app">{appLabel(state.app)}</div>
        </div>
        <div className="exp-side">
          <QuitButton />
          <Equalizer playing={state.playing} />
        </div>
      </div>
      {lyrics}
      <Progress state={state} receivedAt={receivedAt} running={running} onSeek={controls.seek} />
      <Controls
        playing={state.playing}
        onPrev={controls.prev}
        onToggle={controls.toggle}
        onNext={controls.next}
        toggles={toggles}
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
