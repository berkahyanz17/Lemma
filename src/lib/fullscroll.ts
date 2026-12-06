/** Pure helpers for the full-screen lyrics view (tested in Node, see CLAUDE.md, Verification). */

/** Translation that puts the middle of a line (`top`, `height`, measured in the list) in the middle of the box. */
export function centreOffset(boxHeight: number, top: number, height: number): number {
  return boxHeight / 2 - (top + height / 2);
}

/** How a line looks, by how many lines it is from the current one: the current line is bright and sharp,
 *  the others fade and blur a little more the farther they are. */
export function emphasis(distance: number): { opacity: number; blur: number } {
  const d = Math.abs(distance);
  if (d === 0) return { opacity: 1, blur: 0 };
  return { opacity: Math.max(0.15, 0.55 - (d - 1) * 0.12), blur: Math.min(1.5, d * 0.4) };
}

/** Wheel movement that moves the lyrics by hand is limited to what the list can scroll. */
export function clampShift(shift: number, listHeight: number, boxHeight: number): number {
  const reach = Math.max(0, listHeight / 2 + boxHeight / 2);
  return Math.min(reach, Math.max(-reach, shift));
}
