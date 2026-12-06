import { useEffect, useState } from "react";
import { loadAccent } from "../lib/accent";

/** Accent colour for the current cover, or null (use the default) while loading or when it has no colour. */
export function useAccent(art: string | null): string | null {
  const [accent, setAccent] = useState<{ art: string; colour: string | null } | null>(null);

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
