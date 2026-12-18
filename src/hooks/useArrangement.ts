import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { focus, reconcile, step, type Arrangement } from "../lib/arrange";

const KEY = "lemma.arrangement";
/** The pass-through of a swap: the incoming island is in front and a little bigger for this long, then everything settles. */
const SWAP_SETTLE_MS = 180;
const SWAP_END_MS = 520;

function load(): Arrangement {
  try {
    const v = JSON.parse(window.localStorage.getItem(KEY) ?? "null");
    if (v && Array.isArray(v.order) && v.order.every((x: unknown) => typeof x === "string") && typeof v.tick === "number") return v;
  } catch {
    /* storage blocked or damaged: start fresh */
  }
  return { order: [], tick: 0 };
}

function save(a: Arrangement) {
  try {
    window.localStorage.setItem(KEY, JSON.stringify(a));
  } catch {
    /* lasts for this session only */
  }
}

/** A swap in progress: who comes to the centre, who leaves it, and which half of the motion we are in. */
export interface Swap {
  in: string;
  out: string;
  phase: 1 | 2;
}

/** Which island is in the centre, remembered between runs. `ids` are the islands that exist right now. */
export function useArrangement(ids: string[]) {
  const [stored, setStored] = useState<Arrangement>(load);
  const [swap, setSwap] = useState<Swap | null>(null);
  const timers = useRef<number[]>([]);
  const key = ids.join("|");
  const arr = useMemo(() => reconcile(stored, ids), [stored, key]); // eslint-disable-line react-hooks/exhaustive-deps
  const arrRef = useRef(arr);
  arrRef.current = arr;

  useEffect(() => {
    if (arr !== stored) {
      setStored(arr);
      save(arr);
    }
  }, [arr, stored]);
  useEffect(() => () => timers.current.forEach((t) => window.clearTimeout(t)), []);

  const apply = useCallback((next: Arrangement): Arrangement => {
    const before = arrRef.current.order[0];
    if (next === arrRef.current) return next;
    setStored(next);
    save(next);
    const after = next.order[0];
    if (before && after && before !== after) {
      timers.current.forEach((t) => window.clearTimeout(t));
      setSwap({ in: after, out: before, phase: 1 });
      timers.current = [
        window.setTimeout(() => setSwap((s) => (s ? { ...s, phase: 2 } : s)), SWAP_SETTLE_MS),
        window.setTimeout(() => setSwap(null), SWAP_END_MS),
      ];
    }
    return next;
  }, []);

  return {
    order: arr.order,
    swap,
    /** The arrange key: swap or rotate. Returns the new arrangement (its first id is the centre). */
    arrange: useCallback(() => apply(step(arrRef.current)), [apply]),
    /** Bring one island to the centre. Returns the new arrangement. */
    bring: useCallback((id: string) => apply(focus(arrRef.current, id)), [apply]),
  };
}
