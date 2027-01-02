/** Size of the transparent overlay window. Keep in sync with CANVAS_W/H in src-tauri/src/shell/overlay.rs. */
export const CANVAS = { w: 860, h: 290 } as const;

/** Gap between the top of the screen and the pill. */
export const TOP = 10;

/** "lyrics" is the expanded view with room for three lyric lines. */
export type Mode = "hidden" | "compact" | "peek" | "expanded" | "lyrics" | "notice" | "setup" | "fix" | "mini";

/** Pill dimensions per mode, in logical px. */
export const SIZE: Record<Mode, { w: number; h: number; r: number }> = {
  hidden: { w: 120, h: 22, r: 11 },
  compact: { w: 190, h: 38, r: 19 },
  peek: { w: 340, h: 66, r: 33 },
  expanded: { w: 420, h: 172, r: 38 },
  lyrics: { w: 420, h: 262, r: 38 },
  /** Short hint that VLC wants another password; click to fix. */
  notice: { w: 340, h: 66, r: 33 },
  /** The VLC password form. */
  setup: { w: 420, h: 234, r: 30 },
  /** The "Fix this song" form: a search box and a short list of songs. */
  fix: { w: 420, h: 258, r: 30 },
  /** The main pill when another island has the centre: art, title, artist. */
  mini: { w: 200, h: 62, r: 24 },
};

/** The setup island's height by form: the texts differ, and Linux fonts wrap them longer than Windows'. */
export function setupSize(kind: string): { w: number; h: number; r: number } {
  const h = kind === "library" ? 272 : kind === "identify" ? 250 : SIZE.setup.h;
  return { ...SIZE.setup, h };
}

/** The Tools island: icon buttons and a caption line, a short text, or the match with its cover (and the Download? question). */
export const IDENTIFY_SIZE = {
  tools: { w: 300, h: 218, r: 28 },
  /** The Tools island when another island has the centre: Identify and a word. */
  mini: { w: 190, h: 62, r: 24 },
  text: { w: 190, h: 62, r: 31 },
  result: { w: 330, h: 66, r: 30 },
  question: { w: 330, h: 98, r: 30 },
} as const;

/** The Look island: the appearance panel with the games row, big (it has the centre) and small (it sits at the side). A game has its own size. */
export const LOOK_SIZE = {
  big: { w: 420, h: 214, r: 30 },
  mini: { w: 190, h: 62, r: 24 },
} as const;

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export const PAD = 8;

