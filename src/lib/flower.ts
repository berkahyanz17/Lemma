/** A cover drawn locally for a song that has lyrics but no picture: a flower on a coloured background.
 *  The flower and the colour come from the title and the lyrics, half each; the same song always gives the
 *  same picture (a hash breaks ties). Pure, no network, nothing stored. */

export type Flower = "rose" | "sunflower" | "lotus" | "lavender" | "daisy" | "sakura";
export type Mood = "warm" | "sunny" | "cool" | "night" | "fresh" | "soft";

const FLOWER_WORDS: Record<Flower, string[]> = {
  rose: ["love", "heart", "kiss", "red", "desir", "passion", "burn", "fire", "romanc", "darling", "baby", "forever", "mine"],
  sunflower: ["sun", "day", "summer", "light", "gold", "shine", "happy", "smile", "bright", "morning", "warm", "joy", "dance"],
  lotus: ["peace", "calm", "water", "soul", "dream", "river", "ocean", "breath", "float", "quiet", "still", "free", "heal"],
  lavender: ["night", "dark", "sleep", "moon", "blue", "alone", "star", "midnight", "shadow", "silent", "lonely", "sky", "dusk"],
  daisy: ["home", "child", "young", "simple", "innocen", "friend", "play", "garden", "field", "easy", "little", "sweet", "grow"],
  sakura: ["rain", "tear", "goodbye", "spring", "fall", "pink", "memor", "petal", "wind", "miss", "remember", "gone", "cry"],
};

const MOOD_WORDS: Record<Mood, string[]> = {
  warm: ["fire", "burn", "red", "love", "heat", "passion", "blood", "desir", "angry", "fight"],
  sunny: ["sun", "gold", "yellow", "summer", "happy", "smile", "bright", "morning", "joy", "light"],
  cool: ["blue", "ocean", "sea", "water", "rain", "ice", "cold", "river", "sky", "wave"],
  night: ["night", "dark", "moon", "star", "midnight", "shadow", "sleep", "dream", "alone", "silent"],
  fresh: ["green", "grow", "garden", "field", "forest", "tree", "spring", "wild", "free", "leaf"],
  soft: ["soft", "sweet", "pink", "gentle", "tender", "kiss", "baby", "petal", "dear", "cry"],
};

/** Each mood's background: two colours for a gradient. */
const MOOD_BG: Record<Mood, [string, string]> = {
  warm: ["#ff7a59", "#b3243b"],
  sunny: ["#ffd45c", "#f08a24"],
  cool: ["#5bb8f5", "#245ea8"],
  night: ["#6c5bd6", "#1b1f4d"],
  fresh: ["#7fd89a", "#1f7a5a"],
  soft: ["#ffb3cf", "#d65b94"],
};

/** The mood each flower looks best on when the words say nothing about colour. */
const FLOWER_MOOD: Record<Flower, Mood> = {
  rose: "warm",
  sunflower: "sunny",
  lotus: "cool",
  lavender: "night",
  daisy: "fresh",
  sakura: "soft",
};

export function hash(s: string): number {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return h >>> 0;
}

function words(text: string): string[] {
  return text.toLowerCase().match(/[a-z']+/g) ?? [];
}

/** Share of the matched words that went to each key (all zero when nothing matched). */
function shares<K extends string>(table: Record<K, string[]>, text: string): Record<K, number> {
  const keys = Object.keys(table) as K[];
  const hits = Object.fromEntries(keys.map((k) => [k, 0])) as Record<K, number>;
  for (const w of words(text)) {
    for (const k of keys) if (table[k].some((stem) => w.startsWith(stem))) hits[k]++;
  }
  const total = keys.reduce((n, k) => n + hits[k], 0);
  for (const k of keys) hits[k] = total ? hits[k] / total : 0;
  return hits;
}

function pick<K extends string>(table: Record<K, string[]>, title: string, lyrics: string, seed: number, salt: number): K | null {
  const t = shares(table, title);
  const l = shares(table, lyrics);
  const keys = Object.keys(table) as K[];
  const score = (k: K) => 0.5 * t[k] + 0.5 * l[k];
  const best = Math.max(...keys.map(score));
  if (best <= 0) return null;
  const top = keys.filter((k) => Math.abs(score(k) - best) < 1e-9);
  return top[(seed + salt) % top.length];
}

export interface Choice {
  flower: Flower;
  mood: Mood;
}

/** The flower and the background mood for a song. */
export function choose(title: string, lyrics: string): Choice {
  const seed = hash(`${title}|${lyrics.slice(0, 80)}`);
  const flowers = Object.keys(FLOWER_WORDS) as Flower[];
  const flower = pick(FLOWER_WORDS, title, lyrics, seed, 0) ?? flowers[seed % flowers.length];
  const mood = pick(MOOD_WORDS, title, lyrics, seed, 3) ?? FLOWER_MOOD[flower];
  return { flower, mood };
}

const ring = (n: number, draw: (deg: number, i: number) => string) =>
  Array.from({ length: n }, (_, i) => draw((360 / n) * i, i)).join("");

const petal = (deg: number, rx: number, ry: number, dist: number, fill: string, op = 1) =>
  `<ellipse cx="80" cy="${80 - dist}" rx="${rx}" ry="${ry}" fill="${fill}" fill-opacity="${op}" transform="rotate(${deg} 80 80)"/>`;

function drawFlower(f: Flower): string {
  switch (f) {
    case "rose":
      return (
        ring(7, (d) => petal(d, 17, 27, 26, "#c4183c")) +
        ring(6, (d) => petal(d + 30, 14, 22, 17, "#e0315a")) +
        ring(5, (d) => petal(d, 10, 15, 9, "#f2607f")) +
        `<circle cx="80" cy="80" r="6" fill="#a50f32"/>`
      );
    case "sunflower":
      return (
        ring(18, (d) => petal(d, 7, 22, 36, "#ffc61a")) +
        ring(18, (d) => petal(d + 10, 6, 18, 30, "#ffd84a")) +
        `<circle cx="80" cy="80" r="22" fill="#5a3416"/>` +
        ring(10, (d) => petal(d, 2.4, 2.4, 11, "#8a5a2b")) +
        ring(5, (d) => petal(d, 2.2, 2.2, 5, "#8a5a2b"))
      );
    case "lotus":
      return (
        ring(8, (d) => petal(d, 13, 32, 30, "#f7a8c8", 0.95)) +
        ring(8, (d) => petal(d + 22.5, 11, 26, 22, "#fcd2e4")) +
        ring(5, (d) => petal(d, 8, 17, 11, "#fff1f7")) +
        `<circle cx="80" cy="80" r="6" fill="#f3c33c"/>`
      );
    case "lavender":
      return (
        `<path d="M80 150 C80 120 80 90 80 38" stroke="#3d7a4a" stroke-width="4" fill="none" stroke-linecap="round"/>` +
        Array.from({ length: 9 }, (_, i) => {
          const y = 44 + i * 10;
          const s = 1 - i * 0.02;
          return (
            `<ellipse cx="${72}" cy="${y}" rx="${8 * s}" ry="5" fill="#8d6fd6" transform="rotate(-25 72 ${y})"/>` +
            `<ellipse cx="${88}" cy="${y + 4}" rx="${8 * s}" ry="5" fill="#a98be8" transform="rotate(25 88 ${y + 4})"/>`
          );
        }).join("") +
        `<ellipse cx="80" cy="34" rx="5" ry="7" fill="#b9a0f0"/>`
      );
    case "daisy":
      return (
        ring(14, (d) => petal(d, 6.5, 24, 30, "#ffffff")) +
        ring(14, (d) => petal(d + 12, 5.5, 20, 25, "#f4f4f4")) +
        `<circle cx="80" cy="80" r="14" fill="#ffc933"/><circle cx="80" cy="80" r="14" fill="none" stroke="#e8a914" stroke-width="2"/>`
      );
    case "sakura":
      return (
        ring(5, (d) => petal(d, 18, 26, 25, "#ffc2d8")) +
        ring(5, (d) => `<circle cx="80" cy="${80 - 46}" r="5" fill="#ff9dc0" transform="rotate(${d} 80 80)"/>`) +
        ring(5, (d) => `<path d="M80 80 L80 64" stroke="#d6457e" stroke-width="1.6" transform="rotate(${d + 36} 80 80)"/>`) +
        ring(5, (d) => `<circle cx="80" cy="62" r="2.4" fill="#d6457e" transform="rotate(${d + 36} 80 80)"/>`) +
        `<circle cx="80" cy="80" r="4" fill="#d6457e"/>`
      );
  }
}

/** The picture as an SVG data URL. */
export function flowerCover(title: string, lyrics: string): string {
  const { flower, mood } = choose(title, lyrics);
  const [a, b] = MOOD_BG[mood];
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 160">` +
    `<defs><radialGradient id="g" cx="50%" cy="38%" r="80%"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></radialGradient></defs>` +
    `<rect width="160" height="160" fill="url(#g)"/>${drawFlower(flower)}</svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}
