import { useEffect, useState } from "react";
import { loadAccent, type CoverColours } from "../lib/accent";

/** Colours of the current cover, or null (use the theme's own) while loading or when it has no colour. */
export function useAccent(art: string | null): CoverColours | null {
  const [accent, setAccent] = useState<{ art: string; colour: CoverColours | null } | null>(null);

  useEffect(() => {
    if (!art) return;
    let stale = false;
    void loadAccent(art).then((colour) => {
      if (!stale) setAccent({ art, colour });
    });
    return () => {
      stale = true;
    };
  }, [art]);

  // Only trust a result computed for this very cover.
  return art && accent && accent.art === art ? accent.colour : null;
}
