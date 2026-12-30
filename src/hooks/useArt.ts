import { useMemo } from "react";
import { isWebPlayer, LEMON } from "../lib/web";
import { flowerCover } from "../lib/flower";
import type { CoverMode, Lyrics, MediaState } from "../lib/types";
import { useCover } from "./useCover";

/** The cover to show. A browser's own thumbnail is often just the browser's logo, so for web players the
 *  album-art search comes first. With no cover at all, a song that has lyrics gets a generated flower
 *  (`lib/flower.ts`), else a web player's lemon. `art` is the real cover (for the colour picking), `shown`
 *  is what to draw. */
export function useArt(state: MediaState, covers: boolean, lyrics: Lyrics | null, mode: CoverMode = "original"): { art: string | null; shown: string | null } {
  const web = useCover(state.trackKey);
  const isWeb = isWebPlayer(state.app);
  const art = isWeb && covers ? web : (state.art ?? (covers ? web : null));
  const lyricsText = useMemo(() => (lyrics ? lyrics.lines.map((l) => l.text).join(" ") : ""), [lyrics]);
  const flower = useMemo(
    () => {
      if (!state.active) return null;
      if (mode === "flower") return flowerCover(state.title, lyricsText);
      return !art && lyricsText.trim() ? flowerCover(state.title, lyricsText) : null;
    },
    [art, mode, state.active, state.title, lyricsText],
  );
  // The user's choice: no picture at all, or always the flower. The real cover still tints the island.
  if (mode === "none") return { art, shown: null };
  if (mode === "flower") return { art, shown: flower };
  return { art, shown: art ?? flower ?? (isWeb && state.active ? LEMON : null) };
}
