/** Mirrors `MediaState` in src-tauri/src/media/model.rs (camelCase over the wire). */
export interface MediaState {
  active: boolean;
  title: string;
  artist: string;
  album: string;
  app: string;
  playing: boolean;
  positionMs: number;
  durationMs: number;
  /** `data:` URL of the cover art, if the source app provides one. */
  art: string | null;
  /** Identifies the track; lyrics carry the same key. */
  trackKey: string;
  /** How many players can be shown (system media session, VLC). 2 means the user can switch. */
  sources: number;
  /** VLC only (other players leave these at off / 0): shuffle, repeat state, and VLC's own volume in percent. */
  shuffle: boolean;
  repeat: RepeatMode;
  volume: number;
  /** VLC only: names of the next few playlist tracks. */
  upNext: string[];
}

/** Off, repeat the playlist, repeat the current track. */
export type RepeatMode = "off" | "all" | "one";

/** One timed lyric line. `t` is ms from the start of the track. */
export interface LyricLine {
  t: number;
  text: string;
}

export interface Lyrics {
  key: string;
  lines: LyricLine[];
  /** Plain lyrics without timing: shown as a scrollable block instead of following the song. */
  plain?: boolean;
}

/** Live settings from the tray (config.json). */
export interface Settings {
  lyrics: boolean;
  covers: boolean;
  /** Equalizer follows the real audio (else decorative). */
  visualizer: boolean;
  /** Positive delays the lyrics, negative shows them earlier. */
  lyricsOffsetMs: number;
  /** Clock in the small island. */
  clock: boolean;
  /** Show "Up next" for VLC. */
  upNext: boolean;
  /** The island ignores the mouse and fades while hovered. */
  clickThrough: boolean;
  /** Look of the island, see styles/themes.css. */
  theme: ThemeName;
  /** The wheel has been used over the island, so the volume hint stays away. */
  volumeHintSeen: boolean;
}

export const THEMES = ["default", "mint", "glossy", "vibrant", "rose", "midnight", "ocean", "ember"] as const;
export type ThemeName = (typeof THEMES)[number];

/** Cover art fetched from the web for a track whose player gave none. */
export interface Cover {
  key: string;
  /** `data:` URL */
  art: string;
}

export const EMPTY_STATE: MediaState = {
  active: false,
  title: "",
  artist: "",
  album: "",
  app: "",
  playing: false,
  positionMs: 0,
  durationMs: 0,
  art: null,
  trackKey: "",
  sources: 0,
  shuffle: false,
  repeat: "off",
  volume: 0,
  upNext: [],
};

/** How VLC's web interface answered last (see `useVlcLink`). */
export type VlcLink = "ok" | "password" | "down";

/** The library folder (see `LibrarySetup`). */
export interface LibraryInfo {
  root: string | null;
  asked: boolean;
  reachable: boolean;
}
