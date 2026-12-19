import { motion } from "motion/react";
import { Layer } from "../Layer";
import { GameHost } from "../GameHost";
import { GAMES_SIZE } from "../../lib/layout";
import { GAME_IDS, GAME_NAMES, GAME_SIZE, type GameId } from "../../lib/games";
import type { Look } from "./look";

const ICONS: Record<GameId, string> = {
  lemonash: "M3 19 9 7l6 12M13 19l5-9 5 9",
  flymon: "M4 9h6v-5M14 20v-6h6M4 15h6v5M14 4v6h6",
  mack: "M7 18h10M5 13h12M9 8h10",
  zest: "M3 14h18M12 6v16M16 10l4 4",
};

/**
 * The games island: a menu of four one-click games. A game takes over the island and it grows to the game's
 * size; the small island (when another has the centre) is just a button that brings the menu to the centre.
 */
export function GamesIsland({
  big,
  game,
  songKey,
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
      <Layer show={big && game === null} w={GAMES_SIZE.big.w} h={GAMES_SIZE.big.h}>
        <div className="games big">
          <div className="g-head">
            <span>Games</span>
            <span className="g-hint">one click each</span>
          </div>
          <div className="g-row">
            {GAME_IDS.map((id) => (
              <button key={id} type="button" className="g-btn" onClick={() => onPlay(id)}>
                <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
                  <path d={ICONS[id]} />
                </svg>
                <span>{GAME_NAMES[id]}</span>
              </button>
            ))}
          </div>
        </div>
      </Layer>
      <Layer show={!big} w={GAMES_SIZE.mini.w} h={GAMES_SIZE.mini.h}>
        <div className="games mini">
          <div className="q-label">Games</div>
          <div className="q-first">{game ? GAME_NAMES[game] : "Play a game"}</div>
          <div className="q-more">{game ? "paused" : "4 one-click games"}</div>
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
