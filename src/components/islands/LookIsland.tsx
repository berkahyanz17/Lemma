import { useState } from "react";
import { motion } from "motion/react";
import { Layer } from "../Layer";
import { GameHost } from "../GameHost";
import { LOOK_SIZE } from "../../lib/layout";
import { call } from "../../lib/bridge";
import { useHotkeys } from "../../hooks/useHotkeys";
import { THEMES, type Settings, type ThemeName } from "../../lib/types";
import { GAME_IDS, GAME_NAMES, GAME_SIZE, type GameId } from "../../lib/games";
import type { Look } from "./look";

const ICONS: Record<GameId, string> = {
  lemonash: "M3 19 9 7l6 12M13 19l5-9 5 9",
  flymon: "M4 9h6v-5M14 20v-6h6M4 15h6v5M14 4v6h6",
  mack: "M7 18h10M5 13h12M9 8h10",
  zest: "M3 14h18M12 6v16M16 10l4 4",
};

const SWATCH: Record<ThemeName, string> = {
  default: "#141414",
  mint: "#cdeadb",
  glossy: "#8ea2bb",
  vibrant: "#e0508f",
  rose: "#b0425e",
  midnight: "#1d2b66",
  ocean: "#0f6580",
  ember: "#c9531f",
};
const LAYOUT_NAME = { center: "Centre", left: "Left", right: "Right", row: "Row", staggered: "Staggered", fan: "Fan" } as const;

/**
 * The Look island: everything about how Lemma looks (theme, layout, clock, ...) and the four one-click games.
 * A game takes over the island and it grows to the game's size; the small island (when another has the centre)
 * is just a button that brings the panel to the centre.
 */
export function LookIsland({
  big,
  game,
  songKey,
  settings,
  look,
  shown,
  setOver,
  onBring,
  onPlay,
  onClose,
}: {
  big: boolean;
  game: GameId | null;
  songKey: string;
  settings: Settings;
  look: Look;
  shown: boolean;
  setOver: (over: boolean) => void;
  onBring: () => void;
  onPlay: (id: GameId) => void;
  onClose: () => void;
}) {
  const playing = game !== null && big;
  return (
    <motion.div
      className={big ? "pill" : "pill small"}
      initial={false}
      animate={look.animate}
      style={{ zIndex: look.zIndex, pointerEvents: shown ? "auto" : "none" }}
      transition={look.transition}
      onPointerEnter={() => setOver(true)}
      onPointerLeave={() => setOver(false)}
      onClick={big ? undefined : onBring}
    >
      <Layer show={big && game === null} w={LOOK_SIZE.big.w} h={LOOK_SIZE.big.h}>
        <LookPanel settings={settings} onPlay={onPlay} />
      </Layer>
      <Layer show={!big} w={LOOK_SIZE.mini.w} h={LOOK_SIZE.mini.h}>
        <div className="games mini">
          <div className="q-label">Look</div>
          <div className="q-first">{game ? GAME_NAMES[game] : "Theme, layout, games"}</div>
          <div className="q-more">{game ? "paused" : "tap to open"}</div>
        </div>
      </Layer>
      {game && (
        <Layer show={playing} w={GAME_SIZE[game].w} h={GAME_SIZE[game].h}>
          <GameHost key={game} id={game} songKey={songKey} shown={shown && playing} onClose={onClose} />
        </Layer>
      )}
    </motion.div>
  );
}

const set = (key: string, value: boolean | string) => void call("look_set", { key, value });
const act = (key: string) => void call("action_run", { key });

function LookPanel({ settings, onPlay }: { settings: Settings; onPlay: (id: GameId) => void }) {
  const keys = useHotkeys();
  const [caption, setCaption] = useState("");
  const key = (k: string, text: string) => (keys[k] ? `${text}  ·  ${keys[k]}` : text);
  const toggles: { label: string; tip: string; on: boolean; run: () => void }[] = [
    { label: "Clock", tip: "Clock in the small island", on: settings.clock, run: () => set("clock", !settings.clock) },
    { label: "Up next", tip: "Show Up next (VLC)", on: settings.upNext, run: () => set("upNext", !settings.upNext) },
    { label: "Equalizer", tip: "Live equalizer", on: settings.visualizer, run: () => set("visualizer", !settings.visualizer) },
    { label: "Click-through", tip: key("clickThrough", "Click-through (fades when hovered)"), on: settings.clickThrough, run: () => act("clickThrough") },
    { label: "Tools island", tip: key("islands", "Tools island"), on: settings.identifyIsland, run: () => set("identifyIsland", !settings.identifyIsland) },
  ];
  return (
    <div
      className="look"
      onPointerOver={(e) => setCaption((e.target as HTMLElement).closest<HTMLElement>("[data-tip]")?.dataset.tip ?? "")}
      onPointerLeave={() => setCaption("")}
    >
      <div className="look-themes">
        {THEMES.map((t) => (
          <button
            key={t}
            type="button"
            className={settings.theme === t ? "swatch on" : "swatch"}
            style={{ background: SWATCH[t] }}
            data-tip={key("theme", `Theme: ${t[0].toUpperCase()}${t.slice(1)}`)}
            aria-label={`Theme ${t}`}
            aria-pressed={settings.theme === t}
            onClick={() => set("theme", t)}
          />
        ))}
      </div>
      <div className="look-chips">
        {toggles.map((c) => (
          <button key={c.label} type="button" className={c.on ? "chip on" : "chip"} data-tip={c.tip} aria-pressed={c.on} onClick={c.run}>
            {c.label}
          </button>
        ))}
      </div>
      <div className="look-chips">
        <button type="button" className="chip on" data-tip={key("position", "Layout: next")} onClick={() => act("position")}>
          Layout: {LAYOUT_NAME[settings.align]}
        </button>
        <button type="button" className="chip on" data-tip={key("arrange", "Arrange islands")} onClick={() => act("arrange")}>
          Arrange
        </button>
        <button type="button" className="chip on" data-tip={key("monitor", "Move to the next monitor")} onClick={() => act("monitor")}>
          Monitor
        </button>
      </div>
      <div className="g-row slim">
        {GAME_IDS.map((id) => (
          <button key={id} type="button" className="g-btn" data-tip={`Play ${GAME_NAMES[id]}`} onClick={() => onPlay(id)}>
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
              <path d={ICONS[id]} />
            </svg>
            <span>{GAME_NAMES[id]}</span>
          </button>
        ))}
      </div>
      <div className="tools-cap">{caption || "Look and games"}</div>
    </div>
  );
}
