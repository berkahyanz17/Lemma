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
  /** The player offers shuffle / repeat (VLC, or a web/system session that says so). */
  canShuffle: boolean;
  canRepeat: boolean;
  repeat: RepeatMode;
  volume: number;
  /** Playback speed, 1 = normal. */
  rate: number;
  /** Does the player take a speed change from outside (VLC yes, browsers no)? */
  canRate: boolean;
  /** VLC only: names of the next few playlist tracks. */
  upNext: string[];
  /** Other players that are playing too: each gets a small island. */
  others: Other[];
  /** Stable id of the player on show ("VLC#0", "chrome.exe#1"), empty when nothing is active. */
  key: string;
}

/** A player that is playing besides the one on show. `kind` is "system" (another Windows session) or "vlc". */
export interface Other {
  kind: "system" | "vlc";
  app: string;
  title: string;
  artist: string;
  art: string | null;
  /** Stable id of the player (survives a change of title); what `media_focus` takes. */
  key: string;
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

export type BgFit = "fill" | "fit" | "stretch" | "center";

export type CoverMode = "original" | "flower" | "none";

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
  /** Songs are saved automatically (the Save songs toggle). */
  downloads: boolean;
  /** The games island beside the main one (the config key is still "queueIsland"). */
  queueIsland: boolean;
  /** The Identify island beside the main one. */
  identifyIsland: boolean;
  /** Where the island sits and how extra islands are arranged. */
  align: Layout;
  /** The island ignores the mouse and fades while hovered. */
  clickThrough: boolean;
  /** Look of the island, see styles/themes.css. */
  theme: ThemeName;
  /** Which cover is drawn: the song's own (a flower when it has none), always a flower, or none. */
  coverMode: CoverMode;
  /** Animated background of the full-screen lyrics (a video or picture file) and how it looks. */
  bgFile: string | null;
  bgOpacity: number;
  bgDim: number;
  bgBlur: number;
  bgFit: BgFit;
  /** The wheel has been used over the island, so the volume hint stays away. */
  volumeHintSeen: boolean;
}

export type Layout = "center" | "left" | "right" | "row" | "staggered" | "fan";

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
  canShuffle: false,
  canRepeat: false,
  repeat: "off",
  volume: 0,
  rate: 1,
  canRate: false,
  upNext: [],
  others: [],
  key: "",
};

/** How VLC's web interface answered last (see `useVlcLink`). */
export type VlcLink = "ok" | "password" | "down";

/** The library folder (see `LibrarySetup`). */
export interface LibraryInfo {
  root: string | null;
  asked: boolean;
  reachable: boolean;
}

/** A song LRCLIB knows, listed in "Fix this song". */
export interface Candidate {
  title: string;
  artist: string;
  album: string;
  durationS: number;
  /** LRCLIB has synced lyrics for it. */
  synced: boolean;
}

/** The song picked by hand for a track (what the native side stores). */
export type Pick = Omit<Candidate, "synced">;

/** The track on screen and the song picked for it before (see `FixSong`). */
export interface FixInfo {
  playing: boolean;
  title: string;
  artist: string;
  picked: Pick | null;
}

export interface FixSearch {
  items: Candidate[];
  error: string | null;
}

/** What the Identify island shows, from the native side (`identify://state`). */
export interface IdentifyState {
  phase: "idle" | "listening" | "matching" | "match" | "nomatch" | "error" | "nokey";
  /** Auto mode is on. */
  auto: boolean;
  message: string;
  found: { title: string; artist: string; album: string; art: string | null; source: "library" | "acoustid" | "guess" } | null;
  /** The "Download?" question is open. */
  prompt: boolean;
  /** How long one listening lasts, in seconds (the progress arc). */
  listenSecs: number;
}

export const IDENTIFY_IDLE: IdentifyState = { phase: "idle", auto: false, message: "", found: null, prompt: false, listenSecs: 10 };
