/** Playback speed of a state (1 when the player doesn't say). Song time moves `rateOf(state)` seconds per
 *  second, so every clock that extrapolates the position from `receivedAt` multiplies by it. */
export const rateOf = (s: { rate?: number }): number => (s.rate && s.rate > 0 ? s.rate : 1);
