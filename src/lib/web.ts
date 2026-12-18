import lemon from "../assets/lemma-lemon.png";

/** The lemon shown where a web player has no cover. */
export const LEMON = lemon;

const BROWSERS = ["chrome", "msedge", "edge", "firefox", "brave", "opera", "vivaldi"];

/** A browser, or a web app a browser installed (those get an opaque all-caps id as their session id).
 *  Same rule as `is_web` in download/kind.rs. */
export function isWebPlayer(app: string): boolean {
  const id = app.toLowerCase();
  return BROWSERS.some((b) => id.includes(b)) || (app.length >= 16 && /^[A-Z0-9]+$/.test(app));
}
