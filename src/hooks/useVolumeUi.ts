import { useEffect, useRef, useState, type PointerEvent, type WheelEvent } from "react";
import { call } from "../lib/bridge";
import type { Mode } from "../lib/layout";
import type { MediaApi } from "./useMedia";

/** The volume hint: how long the cursor rests before it, and how long it stays. */
const HINT_REST_MS = 2000;
const HINT_MS = 2500;
/** Wheel units per volume step. */
const WHEEL_NOTCH = 100;

/**
 * Volume on the open island: the wheel changes the volume (VLC's own while VLC plays, else Windows'), a hint
 * ("Scroll to change volume") appears once the cursor rests on the island, and after a wheel turn on VLC the new
 * volume is shown for a moment ("VLC volume 60%").
 */
export function useVolumeUi(media: MediaApi, mainMode: Mode, volumeHintSeen: boolean) {
  const { state } = media;
  const isVlc = state.app === "VLC";
  const wheelAcc = useRef(0);
  const volumeWheelAt = useRef(0);
  const [volumeHint, setVolumeHint] = useState<number | null>(null);
  // "Scroll to change volume": shown once the cursor rests on the expanded island, until the wheel is used.
  const [scrollHint, setScrollHint] = useState(false);
  const hintTimers = useRef<number[]>([]);
  const hintShown = useRef(false); // already shown during this hover
  const wheeled = useRef(false);
  const modeRef = useRef<Mode>(mainMode);
  modeRef.current = mainMode;

  const clearHint = () => {
    hintTimers.current.forEach((t) => window.clearTimeout(t));
    hintTimers.current = [];
  };
  useEffect(() => clearHint, []);

  const onPointerMove = (e: PointerEvent<HTMLDivElement>) => {
    clearHint();
    setScrollHint(false);
    if (volumeHintSeen || wheeled.current || hintShown.current) return;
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
  const onPointerLeave = () => {
    clearHint();
    setScrollHint(false);
    hintShown.current = false;
  };

  // Wheel over the island (not the progress bar, which seeks) changes the volume.
  // One mouse notch is 100 units; smooth trackpad scrolling adds up to the same.
  const onWheel = (e: WheelEvent<HTMLDivElement>) => {
    if (mainMode !== "expanded" && mainMode !== "lyrics") return;
    // Over plain lyrics the wheel scrolls the text instead.
    if ((e.target as HTMLElement).closest?.(".plain-lyrics")) return;
    if (!wheeled.current) {
      wheeled.current = true;
      clearHint();
      setScrollHint(false);
      if (!volumeHintSeen) void call("volume_hint_done");
    }
    wheelAcc.current += e.deltaY;
    const notches = Math.trunc(wheelAcc.current / WHEEL_NOTCH);
    if (notches === 0) return;
    wheelAcc.current -= notches * WHEEL_NOTCH;
    // Wheel up = volume up.
    if (isVlc) {
      volumeWheelAt.current = performance.now();
      media.volume(-notches);
    } else {
      void call("volume_step", { steps: -notches });
    }
  };

  // The Tools island's volume buttons: the same step as one wheel notch (positive = louder).
  const step = (steps: number) => {
    if (isVlc) {
      volumeWheelAt.current = performance.now();
      media.volume(steps);
    } else {
      void call("volume_step", { steps });
    }
  };

  useEffect(() => {
    if (!isVlc || performance.now() - volumeWheelAt.current > 1500) return;
    setVolumeHint(state.volume);
    const t = window.setTimeout(() => setVolumeHint(null), 1200);
    return () => window.clearTimeout(t);
  }, [state.volume, isVlc]);

  return { volumeHint, scrollHint, step, onPointerMove, onPointerLeave, onWheel };
}
