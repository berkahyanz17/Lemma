import { useEffect, useState } from "react";
import { call, inTauri, on } from "../lib/bridge";
import { rateOf } from "../lib/rate";
import type { LyricLine, Lyrics, MediaState } from "../lib/types";

// Made-up lines so the UI can be designed in a plain browser (`npm run dev`).
const DEMO_LYRICS: Lyrics = {
  key: "demo",
  lines: [
    { t: 0, text: "" },
    { t: 30_000, text: "This is a demo line" },
    { t: 38_000, text: "Another line that is much longer, to see how it wraps when it does not fit in the island" },
    { t: 46_000, text: "The current one is highlighted" },
    { t: 54_000, text: "" },
    { t: 60_000, text: "And the island scrolls along with the song" },
    { t: 70_000, text: "Instrumental gaps show a note" },
  ],
};

/** Lyrics for the given track, or null while there are none (not found, still loading, disabled). */
export function useLyrics(trackKey: string): Lyrics | null {
  const [latest, setLatest] = useState<Lyrics | null>(inTauri ? null : DEMO_LYRICS);

  useEffect(() => {
    if (!inTauri) return;
    let stale = false;
    // The event may have fired before this component mounted.
    call<Lyrics | null>("get_lyrics").then((l) => {
      if (!stale && l) setLatest(l);
    });
    const off = on<Lyrics>("lyrics://update", setLatest);
    return () => {
      stale = true;
      off();
    };
  }, []);

  return latest && latest.key === trackKey && latest.lines.length > 0 ? latest : null;
}

/** Index of the last line that has started at `posMs`, or -1 before the first one. */
export function indexAt(lines: LyricLine[], posMs: number): number {
  let lo = 0;
  let hi = lines.length - 1;
  let found = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].t <= posMs) {
      found = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return found;
}

/**
 * Which lyric line is current. Instead of polling every frame, it sleeps until the
 * next line is due, so an idle island costs nothing. Seeks and pauses arrive as a new
 * `state`/`receivedAt`, which re-runs the effect.
 */
export function useLyricIndex(
  lyrics: Lyrics | null,
  state: MediaState,
  receivedAt: number,
  offsetMs: number,
): number {
  // The index is stored together with the lyrics it was computed for, so a stale
  // index from the previous track can never be applied to the new one.
  const [tick, setTick] = useState<{ lyrics: Lyrics | null; idx: number }>({ lyrics: null, idx: -1 });

  useEffect(() => {
    if (!lyrics) {
      setTick({ lyrics: null, idx: -1 });
      return;
    }
    let timer: number | undefined;
    const tick = () => {
      const elapsed = state.playing ? (performance.now() - receivedAt) * rateOf(state) : 0;
      const pos = state.positionMs + elapsed - offsetMs;
      const i = indexAt(lyrics.lines, pos);
      setTick({ lyrics, idx: i });
      const next = lyrics.lines[i + 1];
      if (state.playing && next) {
        timer = window.setTimeout(tick, Math.max(30, next.t - pos));
      }
    };
    tick();
    return () => window.clearTimeout(timer);
  }, [lyrics, state.playing, state.positionMs, state.rate, receivedAt, offsetMs]);

  return lyrics && tick.lyrics === lyrics && tick.idx < lyrics.lines.length ? tick.idx : -1;
}
