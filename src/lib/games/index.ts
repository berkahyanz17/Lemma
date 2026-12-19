import { Flymon } from "./flymon";
import { Lemonash } from "./lemonash";
import { Mack } from "./mack";
import type { Game, GameId } from "./types";
import { Zest } from "./zest";

export type { Game, GameId, Palette } from "./types";
export { hashStr } from "./rng";

export const GAME_IDS: GameId[] = ["lemonash", "flymon", "mack", "zest"];

export function makeGame(id: GameId): Game {
  switch (id) {
    case "lemonash":
      return new Lemonash();
    case "flymon":
      return new Flymon();
    case "mack":
      return new Mack();
    case "zest":
      return new Zest();
  }
}

/** Island size per game (the games' own sizes), for the layout before a game exists. */
export const GAME_SIZE: Record<GameId, { w: number; h: number; r: number }> = {
  lemonash: { w: 420, h: 150, r: 28 },
  flymon: { w: 260, h: 220, r: 30 },
  mack: { w: 240, h: 230, r: 30 },
  zest: { w: 360, h: 120, r: 28 },
};

export const GAME_NAMES: Record<GameId, string> = { lemonash: "Lemonash", flymon: "Flymon", mack: "Mack", zest: "Zest" };
