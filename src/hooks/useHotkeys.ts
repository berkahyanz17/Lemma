import { useEffect, useState } from "react";
import { call, inTauri, on } from "../lib/bridge";

/** Action key -> combo text, like `{ playPause: "Ctrl+Alt+K" }`. */
export type Hotkeys = Record<string, string>;

/** What the browser demo shows (no native side to ask). Same as the defaults in hotkeys/mod.rs. */
const DEMO: Hotkeys = {
  pin: "Ctrl+Alt+P",
  lyrics: "Ctrl+Alt+Y",
  playPause: "Ctrl+Alt+K",
  prev: "Ctrl+Alt+J",
  next: "Ctrl+Alt+L",
  quit: "Ctrl+Alt+Q",
  shuffle: "Ctrl+Alt+F",
  repeat: "Ctrl+Alt+O",
  fullLyrics: "Ctrl+Alt+V",
  volumeUp: "Ctrl+Alt+=",
  volumeDown: "Ctrl+Alt+-",
  arrange: "Ctrl+Alt+N",
  islands: "Ctrl+Alt+I",
};

let cache: Hotkeys | null = null;

/** The hotkeys that are really active. Starts from the last known set and updates when Rust registers them. */
export function useHotkeys(): Hotkeys {
  const [keys, setKeys] = useState<Hotkeys>(() => cache ?? (inTauri ? {} : DEMO));
  useEffect(() => {
    let alive = true;
    const apply = (k: Hotkeys) => {
      cache = k;
      if (alive) setKeys(k);
    };
    void call<Hotkeys>("get_hotkeys").then((k) => k && apply(k));
    const off = on<Hotkeys>("hotkeys://changed", apply);
    return () => {
      alive = false;
      off();
    };
  }, []);
  return keys;
}

/** "Keep open (Ctrl+Alt+P)", or just the text when the action has no active hotkey. */
export function withKey(text: string, key: string | undefined): string {
  return key ? `${text} (${key})` : text;
}
