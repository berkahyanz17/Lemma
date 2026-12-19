import type { Mode } from "./layout";

export type SetupKind = "vlc" | "library" | "fix" | "identify";

/** What decides the look of the main island. */
export interface ModeInput {
  /** A short message from the native side (quit hint, update result). */
  flash: boolean;
  setupOpen: boolean;
  setupKind: SetupKind;
  /** The "VLC wants a password" hint. */
  notice: boolean;
  /** Something is playing or paused (a session exists). */
  active: boolean;
  /** The cursor is over an island (never in click-through mode). */
  hovering: boolean;
  pinned: boolean;
  /** Popped open for a moment on a new track or a play/pause change. */
  peek: boolean;
  /** Paused for a while: tucks away. */
  idle: boolean;
  hasLyrics: boolean;
  clickThrough: boolean;
}

/**
 * The main island's mode, in order of priority: message, setup form, notice, nothing to show, open (hover or
 * pinned), peek, tucked away, small. In click-through mode the small island stays on as an ornament.
 */
export function pickMode(i: ModeInput): Mode {
  if (i.flash) return "notice";
  if (i.setupOpen) return i.setupKind === "fix" ? "fix" : "setup";
  if (i.notice && !(i.active && (i.hovering || i.pinned))) return "notice";
  if (!i.active) return i.clickThrough ? "compact" : "hidden";
  if (i.hovering || i.pinned) return i.hasLyrics ? "lyrics" : "expanded";
  if (i.peek) return "peek";
  if (i.idle && !i.clickThrough) return "hidden";
  return "compact";
}
