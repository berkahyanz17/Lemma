import { isWebPlayer, LEMON } from "../lib/web";
import type { MediaState } from "../lib/types";
import { useCover } from "./useCover";

/** The cover to show. A browser's own thumbnail is often just the browser's logo, so for web players the
 *  album-art search comes first; when it finds nothing the lemon is shown instead. `art` is the real cover
 *  (for the colour picking), `shown` is what to draw. */
export function useArt(state: MediaState, covers: boolean): { art: string | null; shown: string | null } {
  const web = useCover(state.trackKey);
  const isWeb = isWebPlayer(state.app);
  const art = isWeb && covers ? web : (state.art ?? (covers ? web : null));
  return { art, shown: art ?? (isWeb && state.active ? LEMON : null) };
}
