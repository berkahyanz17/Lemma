import { useEffect, useState } from "react";
import { on } from "../lib/bridge";

/** Seconds left on the sleep timer, or null when it is off (the timer itself runs in Rust). */
export function useSleep(): number | null {
  const [left, setLeft] = useState<number | null>(null);
  useEffect(() => on<number | null>("sleep://left", setLeft), []);
  return left;
}

/** "23m" (minutes round up) or "40s" in the last minute; same as `plan::label` in Rust. */
export function sleepLabel(left: number): string {
  return left < 60 ? `${left}s` : `${Math.ceil(left / 60)}m`;
}
