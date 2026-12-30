/** Pure helpers for the full-screen lyrics view (tested in Node, see CLAUDE.md, Verification). */

/** Translation that puts the middle of a line (`top`, `height`, measured in the list) in the middle of the box. */
export function centreOffset(boxHeight: number, top: number, height: number): number {
  return boxHeight / 2 - (top + height / 2);
}

/** How a line looks, by its distance from the current one (negative = already sung): the current line is
 *  full white, upcoming lines are dimmer, sung lines dimmer still, and both fade the farther they are.
 *  No blur: it makes far lines unreadable. */
export function emphasis(distance: number): { opacity: number } {
  const d = Math.abs(distance);
  if (d === 0) return { opacity: 1 };
  const start = distance < 0 ? 0.32 : 0.5;
  return { opacity: Math.max(0.14, start - (d - 1) * 0.08) };
}

/** Plain (untimed) lyrics follow the song's progress. The first and last bit of a song are usually
 *  music without words, so the text starts moving at 6% and has reached the end by 94%.
 *  Returns the scrollTop for a text of `scrollable` pixels (scrollHeight - clientHeight). */
export function plainTarget(positionMs: number, durationMs: number, scrollable: number): number {
  if (durationMs <= 0 || scrollable <= 0) return 0;
  const p = positionMs / durationMs;
  const f = Math.min(1, Math.max(0, (p - 0.06) / 0.88));
  return Math.round(f * scrollable);
}

/** Wheel movement that moves the lyrics by hand is limited to what the list can scroll. */
export function clampShift(shift: number, listHeight: number, boxHeight: number): number {
  const reach = Math.max(0, listHeight / 2 + boxHeight / 2);
  return Math.min(reach, Math.max(-reach, shift));
}
