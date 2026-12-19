/**
 * Where the islands go inside the canvas, and which one has the centre. Pure (no React), so it is
 * checked on its own. Slot 0 is the big island in the middle; the others are small and sit around it.
 */
import { CANVAS, PAD, TOP, type Rect } from "./layout";

import type { Layout } from "./types";
export type { Layout };
export const LAYOUTS: readonly Layout[] = ["center", "left", "right", "row", "staggered", "fan"];

export interface Box {
  w: number;
  h: number;
}

/** Top-left corner in canvas px, plus the look of the island at that spot. */
export interface Place {
  x: number;
  y: number;
  scale: number;
  rotate: number;
  z: number;
  /** 1 = normal; a little less for islands tucked behind. */
  opacity: number;
}

/** Gap kept to the screen edge when the group hugs the left or right. */
export const EDGE = 16;

const GAP: Record<Layout, number> = { center: 10, left: 10, right: 10, row: 16, staggered: 6, fan: 0 };

/** Which side of the big island slot `i` of `n` goes to: -1 left, 1 right. */
function sideOf(layout: Layout, i: number, n: number): -1 | 1 {
  if (layout === "left") return 1;
  if (layout === "right") return -1;
  if (n === 2) return 1; // one small island: to the right
  return i % 2 === 1 ? -1 : 1;
}

export function place(layout: Layout, boxes: Box[]): Place[] {
  const n = boxes.length;
  if (n === 0) return [];
  const W = CANVAS.w;
  const big = boxes[0];
  const bigX = layout === "left" ? EDGE : layout === "right" ? W - EDGE - big.w : (W - big.w) / 2;
  const out: Place[] = [{ x: bigX, y: TOP, scale: 1, rotate: 0, z: 30, opacity: 1 }];

  // Walk outward on each side; if the row would leave the canvas the islands overlap a little.
  const sides: Record<string, number[]> = { "-1": [], "1": [] };
  for (let i = 1; i < n; i++) sides[String(sideOf(layout, i, n))].push(i);
  const step = (i: number) => boxes[i].w + (layout === "fan" ? -0.18 * boxes[i].w : GAP[layout]);
  for (const side of [-1, 1] as const) {
    const idx = sides[String(side)];
    if (idx.length === 0) continue;
    const fan = layout === "fan";
    const limit = side === 1 ? W - EDGE : EDGE;
    // x of each island on this side for a squeeze factor f (1 = full spacing); outer ones overlap when f < 1.
    const xs = (f: number) => {
      let shift = 0; // how far further out than the first island on this side
      return idx.map((i, k) => {
        const b = boxes[i];
        if (k > 0) shift += step(idx[k - 1]) * f;
        const first =
          side === 1
            ? fan ? bigX + big.w - 0.18 * b.w : bigX + big.w + GAP[layout]
            : fan ? bigX - 0.82 * b.w : bigX - b.w - GAP[layout];
        return first + side * shift;
      });
    };
    const fits = (f: number) => xs(f).every((x, k) => (side === 1 ? x + boxes[idx[k]].w <= limit : x >= limit));
    let f = 1;
    while (f > 0 && !fits(f)) f = Math.max(0, f - 0.05);
    const placed = xs(f);
    for (const [k, i] of idx.entries()) {
      const b = boxes[i];
      const placeX = placed[k];
      let y = TOP;
      let scale = 1;
      let rotate = 0;
      let z = 20 - i;
      let opacity = 1;
      if (layout === "row") y = Math.max(TOP, TOP + (big.h - b.h) / 2);
      if (layout === "staggered") y = TOP + 34;
      if (layout === "fan") {
        y = TOP + 14;
        scale = 0.92;
        rotate = side * 7;
        z = 10 - i;
        opacity = 0.9;
      }
      out[i] = { x: placeX, y, scale, rotate, z, opacity };
    }
  }
  if (n === 1 && layout !== "left" && layout !== "right") out[0].x = (W - big.w) / 2;
  return out;
}

/** The part of the canvas that takes the mouse for one island. The first one also covers the screen edge above it. */
export function hitOf(p: Place, b: Box, first: boolean, rotated = false): Rect {
  const pad = PAD + (rotated ? 10 : 0);
  const top = first ? 0 : Math.max(0, p.y - pad);
  return { x: p.x - pad, y: top, w: b.w + pad * 2, h: p.y + b.h + pad - top };
}

/** Which island has the centre, and how far through the swap sequence we are. */
export interface Arrangement {
  order: string[];
  tick: number;
}

const RANK: Record<string, number> = { games: 1, identify: 2 };
/** Players (`p:<key>`, the one on show first as it is listed first) come before the games and identify. */
const rank = (id: string) => (id.startsWith("p:") ? 0 : RANK[id] ?? 9);
const inRankOrder = (ids: string[]) => ids.every((id, i) => i === 0 || rank(ids[i - 1]) <= rank(id));

/**
 * Keep the known islands in their order, drop the gone ones, add new ones at the end. While nobody has
 * arranged anything (the order is still the default one) a new island goes to its default place instead,
 * so it doesn't matter which island happened to appear first.
 */
export function reconcile(a: Arrangement, ids: string[]): Arrangement {
  const kept = a.order.filter((id) => ids.includes(id));
  const added = ids.filter((id) => !kept.includes(id));
  let order = [...kept, ...added];
  if (added.length > 0 && inRankOrder(kept)) order = [...order].sort((x, y) => rank(x) - rank(y));
  return order.length === a.order.length && order.every((id, i) => id === a.order[i]) ? a : { ...a, order };
}

/**
 * One press of the arrange key. Two islands trade places. Three: the centre one swaps with the left one,
 * then the right one, alternately: six presses give all six orders. More than three rotate by one.
 */
export function step(a: Arrangement): Arrangement {
  const o = [...a.order];
  if (o.length < 2) return a;
  if (o.length > 3) return { order: [...o.slice(1), o[0]], tick: a.tick + 1 };
  const other = o.length === 2 ? 1 : a.tick % 2 === 0 ? 1 : 2;
  [o[0], o[other]] = [o[other], o[0]];
  return { order: o, tick: a.tick + 1 };
}

/** Bring one island to the centre by trading places with the one there (a click on a small island). */
export function focus(a: Arrangement, id: string): Arrangement {
  const at = a.order.indexOf(id);
  if (at <= 0) return a;
  const o = [...a.order];
  [o[0], o[at]] = [o[at], o[0]];
  return { ...a, order: o };
}
