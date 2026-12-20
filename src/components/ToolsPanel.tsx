import { useState, type ReactNode } from "react";
import { call } from "../lib/bridge";
import { useHotkeys } from "../hooks/useHotkeys";
import type { SetupKind } from "../lib/mode";
import type { IdentifyState } from "../lib/types";
import { IdentifyDot } from "./IdentifyPill";
import { sleepLabel } from "../hooks/useSleep";

/** One icon button. `key` is the hotkey action it shares (for the caption), `on` lights a toggle. */
interface Tool {
  id: string;
  label: string;
  key?: string;
  icon: ReactNode;
  run: () => void;
  on?: boolean;
  toggle?: boolean;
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
  lyrics: svg(<path d="M4 6h16M4 11h16M4 16h10" />),
  full: svg(<path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />),
  earlier: svg(<path d="M13 6l-6 6 6 6M19 6l-6 6 6 6" />),
  later: svg(<path d="M5 6l6 6-6 6M11 6l6 6-6 6" />),
  reset: svg(<path d="M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16zM12 8v4l3 2" />),
  volDown: svg(<path d="M4 10v4h3l4 3.5v-11L7 10zM15 12h5" />),
  volUp: svg(<path d="M4 10v4h3l4 3.5v-11L7 10zM15 12h5M17.5 9.5v5" />),
  vlc: svg(<path d="M9 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM12 12h9M18 12v3M21 12v2" />),
  sleep: svg(<path d="M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5zM15 4h4l-4 4h4" />),
  update: svg(<path d="M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 16V8M8.5 11.5 12 8l3.5 3.5" />),
};

export interface ToolsInfo {
  sleepLeft: number | null;
  vlc: boolean;
  lyricsOn: boolean;
  autoSave: boolean;
  openSetup: (kind: SetupKind) => void;
}

const act = (key: string) => () => void call("action_run", { key });
const tool = (id: string) => () => void call("tools_run", { id });

/** The Tools island: every small action as an icon button, and a caption line that names the hovered one. */
export function ToolsPanel({ state, info }: { state: IdentifyState; info: ToolsInfo }) {
  const keys = useHotkeys();
  const [caption, setCaption] = useState("");

  const song: Tool[] = [
    { id: "fix", label: "Fix this song", icon: ICON.fix, run: () => info.openSetup("fix") },
    ...(info.vlc ? [{ id: "name", label: "Name this file from its sound", icon: ICON.name, run: tool("name-file") }] : []),
    { id: "retry", label: "Retry lyrics and cover", key: "retry", icon: ICON.retry, run: act("retry") },
    { id: "save", label: "Save this song now", icon: ICON.save, run: tool("save-now") },
    { id: "auto", label: info.autoSave ? "Save songs automatically: on" : "Save songs automatically: off", key: "saveSongs", icon: ICON.auto, run: act("saveSongs"), on: info.autoSave, toggle: true },
  ];
  const lyrics: Tool[] = [
    { id: "lyrics", label: info.lyricsOn ? "Lyrics: shown" : "Lyrics: hidden", key: "lyrics", icon: ICON.lyrics, run: act("lyrics"), on: info.lyricsOn, toggle: true },
    { id: "full", label: "Full-screen lyrics", key: "fullLyrics", icon: ICON.full, run: act("fullLyrics") },
    { id: "earlier", label: "Lyrics earlier", key: "earlier", icon: ICON.earlier, run: act("earlier") },
    { id: "later", label: "Lyrics later", key: "later", icon: ICON.later, run: act("later") },
    { id: "reset", label: "Reset lyrics timing", key: "resetTiming", icon: ICON.reset, run: act("resetTiming") },
  ];
  const system: Tool[] = [
    ...(info.vlc
      ? [
          { id: "vd", label: "VLC volume down", key: "volumeDown", icon: ICON.volDown, run: act("volumeDown") },
          { id: "vu", label: "VLC volume up", key: "volumeUp", icon: ICON.volUp, run: act("volumeUp") },
          { id: "vs", label: "VLC setup", icon: ICON.vlc, run: () => info.openSetup("vlc") },
        ]
      : []),
    {
      id: "sleep",
      label: info.sleepLeft === null ? "Sleep timer: off" : `Sleep timer: ${sleepLabel(info.sleepLeft)} left`,
      key: "sleep",
      icon: ICON.sleep,
      run: act("sleep"),
      on: info.sleepLeft !== null,
      toggle: true,
    },
    { id: "update", label: "Check for updates", icon: ICON.update, run: tool("update") },
  ];

  const text = (t: Tool) => (t.key && keys[t.key] ? `${t.label}  ·  ${keys[t.key]}` : t.label);
  const identifyTip = state.auto ? "Auto identify is on: tap to stop" : state.phase === "listening" || state.phase === "matching" ? "Listening: tap to cancel" : "Identify song  ·  hold for auto";
  const button = (t: Tool) => (
    <button
      key={t.id}
      type="button"
      className={`tool${t.toggle ? (t.on ? " on" : " off") : ""}`}
      data-tip={text(t)}
      aria-label={t.label}
      aria-pressed={t.toggle ? t.on : undefined}
      onClick={t.run}
    >
      {t.icon}
    </button>
  );

  return (
    <div
      className="tools"
      onPointerOver={(e) => setCaption((e.target as HTMLElement).closest<HTMLElement>("[data-tip]")?.dataset.tip ?? "")}
      onPointerLeave={() => setCaption("")}
    >
      <div className="tools-row">
        <IdentifyDot state={state} tip={identifyTip} />
        {song.map(button)}
      </div>
      <div className="tools-row">{lyrics.map(button)}</div>
      <div className="tools-row">{system.map(button)}</div>
      <div className="tools-cap" aria-live="polite">
        {caption || "Tools"}
      </div>
    </div>
  );
}
