import { useEffect, useState } from "react";
import { on } from "../lib/bridge";

/** How long a message from the native side (update check result) stays. */
export const MESSAGE_MS = 6000;

/** A short message shown in the notice view instead of the usual content. */
export interface Flash {
  icon: string;
  title: string;
  detail: string;
  ms: number;
}

/** The message on show (the quit hint, an update result, a "Fix this song" result), and how to set it. */
export function useFlash() {
  const [flash, setFlash] = useState<Flash | null>(null);
  useEffect(
    () =>
      on<{ title: string; detail: string; ms?: number | null }>("lemma://message", (m) =>
        setFlash({ icon: "i", title: m.title, detail: m.detail, ms: m.ms ?? MESSAGE_MS }),
      ),
    [],
  );
  useEffect(() => {
    if (!flash) return;
    const t = window.setTimeout(() => setFlash(null), flash.ms);
    return () => window.clearTimeout(t);
  }, [flash]);
  return { flash, setFlash };
}
