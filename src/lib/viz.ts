import { inTauri, on } from "./bridge";

/** Levels 0..1 of the equalizer bars, from the system audio (see src-tauri/src/viz/wasapi.rs). */
export type Bands = number[];

type Listener = (bands: Bands) => void;

const listeners = new Set<Listener>();
let stopListening: (() => void) | null = null;

/** Subscribe to live bar levels. Returns an unsubscribe function. Does nothing outside Tauri. */
export function subscribeBands(fn: Listener): () => void {
  if (!inTauri) return () => {};
  listeners.add(fn);
  // One native listener shared by every subscriber.
  if (!stopListening) {
    stopListening = on<Bands>("viz://bands", (bands) => listeners.forEach((l) => l(bands)));
  }
  return () => {
    listeners.delete(fn);
    if (listeners.size === 0 && stopListening) {
      stopListening();
      stopListening = null;
    }
  };
}
