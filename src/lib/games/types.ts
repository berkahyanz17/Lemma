export type GameId = "lemonash" | "flymon" | "mack" | "zest";
export type Phase = "ready" | "running" | "over";

/** Colours a game draws with, taken from the current theme (the lemon itself is always yellow). */
export interface Palette {
  /** The theme's text colour at the given opacity. */
  fg(alpha: number): string;
  /** The theme's accent (the cover's colour when there is one). */
  accent: string;
  lemon: string;
  lemonDark: string;
}

/** A one-button game: pure state plus a draw function, so the rules can be tested without a browser. */
export interface Game {
  readonly id: GameId;
  readonly name: string;
  /** Size of the island while the game is on, in px. */
  readonly w: number;
  readonly h: number;
  phase: Phase;
  score: number;
  /** Back to the "click to play" screen. The same seed always gives the same level. */
  reset(seed: number): void;
  /** One click: start, jump, flap, drop, squeeze. */
  press(): void;
  /** Move on by `dt` seconds (only called while running). */
  step(dt: number): void;
  draw(ctx: CanvasRenderingContext2D, pal: Palette): void;
}
