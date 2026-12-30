import { useState, type ReactNode } from "react";
import { call } from "../lib/bridge";
import { useHotkeys } from "../hooks/useHotkeys";
import type { SetupKind } from "../lib/mode";
import type { CoverMode, IdentifyState } from "../lib/types";
import { IdentifyDot } from "./IdentifyPill";
import { sleepLabel } from "../hooks/useSleep";

/** One icon button. `key` is the hotkey action it shares (for the caption), `on` lights a toggle. */
interface Tool {
  id: string;
  label: string;
  /** One short line under the name in the caption: what the button is for. */
  desc?: string;
  key?: string;
  icon: ReactNode;
  run: () => void;
  on?: boolean;
  toggle?: boolean;
  /** Small text under the icon (the current speed). */
  badge?: string;
}

const svg = (d: ReactNode) => (
  <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
    {d}
  </svg>
);

const ICON = {
  fix: svg(<path d="M4 20l1-4L16 5l3 3L8 19zM14 7l3 3" />),
  name: svg(<path d="M7 3h7l4 4v14H7zM14 3v4h4M10 14v3M12.5 12v5M15 15v2" />),
  retry: svg(<path d="M20 12a8 8 0 1 1-2.6-5.9M20 4v4.5h-4.5" />),
  save: svg(<path d="M12 4v11M7.5 11 12 15.5 16.5 11M5 20h14" />),
  auto: svg(<path d="M5 4h11l3 3v13H5zM8 4v5h7V4M8 20v-6h8v6" />),
  earlier: svg(<path d="M13 6l-6 6 6 6M19 6l-6 6 6 6" />),
  later: svg(<path d="M5 6l6 6-6 6M11 6l6 6-6 6" />),
  reset: svg(<path d="M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16zM12 8v4l3 2" />),
  volDown: svg(<path d="M4 10v4h3l4 3.5v-11L7 10zM15 12h5" />),
  volUp: svg(<path d="M4 10v4h3l4 3.5v-11L7 10zM15 12h5M17.5 9.5v5" />),
  vlc: svg(<path d="M9 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM12 12h9M18 12v3M21 12v2" />),
  sleep: svg(<path d="M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5zM15 4h4l-4 4h4" />),
  lyrics: svg(<path d="M5 6h14M5 11h9M5 16h12M5 21h6" />),
  cover: svg(<path d="M5 5h14v14H5zM5 15l4-4 4 4 2-2 4 4M15.5 9.5h.01" />),
  look: svg(<path d="M12 9.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5zM12 3c1.6 0 2.5 1.5 2.5 3.5S13.6 9.5 12 9.5 9.5 8.5 9.5 6.5 10.4 3 12 3zM12 21c-1.6 0-2.5-1.5-2.5-3.5s.9-3 2.5-3 2.5 1 2.5 3-.9 3.5-2.5 3.5zM3 12c0-1.6 1.5-2.5 3.5-2.5s3 .9 3 2.5-1 2.5-3 2.5S3 13.6 3 12zM21 12c0 1.6-1.5 2.5-3.5 2.5s-3-.9-3-2.5 1-2.5 3-2.5S21 10.4 21 12z" />),
  speedDown: svg(<path d="M4 18a8 8 0 1 1 16 0M12 18l4-5M7 18h.01M17 18h.01M16 4h5" />),
  speedUp: svg(<path d="M4 18a8 8 0 1 1 16 0M12 18l4-5M7 18h.01M17 18h.01M16 4h5M18.5 1.5v5" />),
  playlist: svg(<path d="M4 6h12M4 11h12M4 16h7M16 14v6M13 17h6" />),
  update: svg(<path d="M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 16V8M8.5 11.5 12 8l3.5 3.5" />),
};

export interface ToolsInfo {
  sleepLeft: number | null;
  vlc: boolean;
  autoSave: boolean;
  /** Fetch lyrics / fetch cover art switches, and which cover is drawn. */
  lyricsOn: boolean;
  coversOn: boolean;
  coverMode: CoverMode;
  /** Playback speed of the song on show (1 = normal). */
  rate: number;
  canRate: boolean;
  /** The lyric line that is on now (null = no timed lyrics for this song) and the timing offset. */
  lyricLine: string | null;
  offsetMs: number;
  /** The same volume step as one turn of the wheel; `volumeHint` is VLC's volume for a moment after it. */
  volumeStep: (steps: number) => void;
  volumeHint: number | null;
  openSetup: (kind: SetupKind) => void;
}

const act = (key: string) => () => void call("action_run", { key });
const set = (key: string, value: boolean | string) => () => void call("look_set", { key, value });
const tool = (id: string) => () => void call("tools_run", { id });

/** The Tools island: every small action as an icon button, and a caption line that names the hovered one. */
export function ToolsPanel({ state, info }: { state: IdentifyState; info: ToolsInfo }) {
  const keys = useHotkeys();
  const [caption, setCaption] = useState({ tip: "", desc: "" });

  const song: Tool[] = [
    { id: "fix", label: "Fix this song", desc: "Pick the right lyrics and cover by hand", icon: ICON.fix, run: () => info.openSetup("fix") },
    ...(info.vlc
      ? [{ id: "name", label: "Name file from its sound", desc: "Title and artist by sound, file not changed", icon: ICON.name, run: tool("name-file") }]
      : []),
    { id: "retry", label: "Retry lyrics and cover", desc: "Look for them again", key: "retry", icon: ICON.retry, run: act("retry") },
    { id: "save", label: "Save this song now", desc: "Download it to your library", icon: ICON.save, run: tool("save-now") },
    {
      id: "auto",
      label: info.autoSave ? "Save songs automatically: on" : "Save songs automatically: off",
      desc: "Streamed songs, after 20 s of playing",
      key: "saveSongs",
      icon: ICON.auto,
      run: act("saveSongs"),
      on: info.autoSave,
      toggle: true,
    },
  ];
  const coverLook: Record<CoverMode, string> = { original: "the song's own", flower: "always a flower", none: "none" };
  const fetchers: Tool[] = [
    { id: "fl", label: info.lyricsOn ? "Fetch lyrics: on" : "Fetch lyrics: off", desc: "Look the lyrics up online", icon: ICON.lyrics, run: set("lyrics", !info.lyricsOn), on: info.lyricsOn, toggle: true },
    { id: "fc", label: info.coversOn ? "Fetch cover art: on" : "Fetch cover art: off", desc: "Look the cover up online", icon: ICON.cover, run: set("covers", !info.coversOn), on: info.coversOn, toggle: true },
    { id: "cm", label: `Cover: ${coverLook[info.coverMode]}`, desc: "Tap to switch: own cover, flower, none", icon: ICON.look, run: set("coverMode", "next"), on: info.coverMode !== "original", toggle: true },
  ];
  const speedText = `${Number(info.rate.toFixed(2))}x`;
  const speedOn = info.canRate && Math.abs(info.rate - 1) > 0.01;
  const speedDesc = (what: string) => (info.canRate ? `${what}: 0.5x to 2x, then back to 1x` : "This player doesn't allow speed changes");
  fetchers.push(
    { id: "sd", label: `Slower: ${speedText}`, desc: speedDesc("Tap to slow down"), badge: speedText, icon: ICON.speedDown, run: tool("speed-down"), on: speedOn, toggle: true },
    { id: "su", label: `Faster: ${speedText}`, desc: speedDesc("Tap to speed up"), badge: speedText, icon: ICON.speedUp, run: tool("speed-up"), on: speedOn, toggle: true },
  );
  if (info.vlc) {
    fetchers.push({ id: "pl", label: "Playlist from folder", desc: "Add a folder's songs to VLC", icon: ICON.playlist, run: tool("playlist") });
  }
  const system: Tool[] = [
    { id: "vd", label: "Volume down", desc: "One step, like a wheel turn", key: "volumeDown", icon: ICON.volDown, run: () => info.volumeStep(-1) },
    { id: "vu", label: "Volume up", desc: "One step, like a wheel turn", key: "volumeUp", icon: ICON.volUp, run: () => info.volumeStep(1) },
    ...(info.vlc ? [{ id: "vs", label: "VLC setup", desc: "Connect Lemma to VLC", icon: ICON.vlc, run: () => info.openSetup("vlc") }] : []),
    {
      id: "sleep",
      label: info.sleepLeft === null ? "Sleep timer: off" : `Sleep timer: ${sleepLabel(info.sleepLeft)} left`,
      desc: "Pause after 15 to 90 min, fading out",
      key: "sleep",
      icon: ICON.sleep,
      run: act("sleep"),
      on: info.sleepLeft !== null,
      toggle: true,
    },
    { id: "update", label: "Check for updates", desc: "See if a newer Lemma is out", icon: ICON.update, run: tool("update") },
  ];
  const timing = (id: string, label: string, key: string, desc: string, icon: ReactNode): Tool => ({ id, label, desc, key, icon, run: act(key) });
  const earlier = timing("earlier", "Lyrics earlier", "earlier", "Show each line a little sooner", ICON.earlier);
  const later = timing("later", "Lyrics later", "later", "Show each line a little later", ICON.later);
  const reset = timing("reset", "Reset lyrics timing", "resetTiming", "Back to zero", ICON.reset);
  const offset = `${info.offsetMs > 0 ? "+" : info.offsetMs < 0 ? "-" : ""}${(Math.abs(info.offsetMs) / 1000).toFixed(1)} s`;

  const hotkey = (t: Tool) => (t.key && keys[t.key] ? `  ·  ${keys[t.key]}` : "");
  const identifyTip = state.auto ? "Auto identify is on: tap to stop" : state.phase === "listening" || state.phase === "matching" ? "Listening: tap to cancel" : "Identify song  ·  hold for auto";
  const button = (t: Tool) => (
    <button
      key={t.id}
      type="button"
      className={`tool${t.toggle ? (t.on ? " on" : " off") : ""}`}
      data-tip={t.label + hotkey(t)}
      data-desc={t.desc ?? ""}
      aria-label={t.label}
      aria-pressed={t.toggle ? t.on : undefined}
      onClick={t.run}
    >
      {t.icon}
      {t.badge && <span className="tool-badge">{t.badge}</span>}
    </button>
  );
  const shown = info.volumeHint !== null ? { tip: `VLC volume ${info.volumeHint}%`, desc: "" } : caption.tip ? caption : { tip: "Tools", desc: "" };

  return (
    <div
      className="tools"
      onPointerOver={(e) => {
        const el = (e.target as HTMLElement).closest<HTMLElement>("[data-tip]");
        setCaption({ tip: el?.dataset.tip ?? "", desc: el?.dataset.desc ?? "" });
      }}
      onPointerLeave={() => setCaption({ tip: "", desc: "" })}
    >
      <div className="tools-row">
        <IdentifyDot state={state} tip={identifyTip} desc="Listen to the PC audio and name the song" />
        {song.map(button)}
      </div>
      <div className="tools-row">{fetchers.map(button)}</div>
      <div className="tools-row">
        {button(earlier)}
        <div className="lyr" aria-label="Lyrics timing">
          <span className="lyr-off">{info.lyricLine === null ? "No timed lyrics" : offset}</span>
          <span className="lyr-line">{info.lyricLine ? info.lyricLine : info.lyricLine === null ? "" : "..."}</span>
        </div>
        {button(later)}
        {button(reset)}
      </div>
      <div className="tools-row">{system.map(button)}</div>
      <div className="tools-cap" aria-live="polite">
        <span className="cap-t">{shown.tip}</span>
        <span className="cap-d">{shown.desc}</span>
      </div>
    </div>
  );
}
