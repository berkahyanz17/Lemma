/**
 * Picks the colours of a cover, the way music apps do:
 *  1. group the pixels into a handful of colour clusters (k-means in OKLab, so "close" means close to
 *     the eye, and small details or noise don't decide);
 *  2. skip the extremes: near-black, near-white and grey clusters say nothing about the colour;
 *  3. prefer clusters that are both vivid and really present; a dull cover falls back to a smaller,
 *     colourful cluster instead of a muddy big one;
 *  4. make the result readable: the accent is raised until it has enough contrast against the dark
 *     base colour (the base is the cover's colour, darkened, for backgrounds).
 * Pure functions, so they are tested without a browser (see CLAUDE.md, Verification).
 */

export interface CoverColours {
  /** Light, readable colour for buttons, bars and icons. */
  accent: string;
  /** The cover's colour, darkened: a background that still looks like the cover. */
  base: string;
}

const K = 5;
const ITERATIONS = 8;
/** Clusters this dark, this light or this colourless are not "the colour of the cover". */
const MIN_L = 0.18;
const MAX_L = 0.93;
const MIN_CHROMA = 0.04;
/** A cluster must cover at least this share of the cover to count. */
const MIN_SHARE = 0.02;
/** Chroma that counts as fully vivid, and the chroma below which a cluster is "dull". */
const VIVID = 0.15;
const DULL = 0.07;
/** WCAG contrast the accent must reach against the base. */
const MIN_CONTRAST = 4.5;

type Lab = [number, number, number];

// --- colour maths (sRGB <-> OKLab) -----------------------------------------------------------

const toLinear = (c: number): number => {
  const v = c / 255;
  return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
};
const fromLinear = (v: number): number => {
  const c = v <= 0.0031308 ? v * 12.92 : 1.055 * Math.max(v, 0) ** (1 / 2.4) - 0.055;
  return Math.round(Math.min(1, Math.max(0, c)) * 255);
};

export function rgbToOklab(r: number, g: number, b: number): Lab {
  const lr = toLinear(r);
  const lg = toLinear(g);
  const lb = toLinear(b);
  const l = Math.cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb);
  const m = Math.cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb);
  const s = Math.cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb);
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ];
}

/** Linear sRGB (not clamped) for an OKLab colour. */
function oklabToLinear(L: number, a: number, b: number): [number, number, number] {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ];
}

const inGamut = (rgb: [number, number, number]): boolean => rgb.every((v) => v >= -0.0005 && v <= 1.0005);

/** OKLCH to an sRGB triple; chroma is reduced until the colour fits in sRGB (hue and lightness kept). */
export function oklchToRgb(L: number, C: number, hueDeg: number): [number, number, number] {
  const h = (hueDeg * Math.PI) / 180;
  let chroma = C;
  let lin = oklabToLinear(L, chroma * Math.cos(h), chroma * Math.sin(h));
  for (let i = 0; i < 24 && !inGamut(lin); i++) {
    chroma *= 0.92;
    lin = oklabToLinear(L, chroma * Math.cos(h), chroma * Math.sin(h));
  }
  return [fromLinear(lin[0]), fromLinear(lin[1]), fromLinear(lin[2])];
}

const css = ([r, g, b]: [number, number, number]): string => `rgb(${r} ${g} ${b})`;

/** WCAG relative luminance of an sRGB triple. */
function luminance([r, g, b]: [number, number, number]): number {
  return 0.2126 * toLinear(r) + 0.7152 * toLinear(g) + 0.0722 * toLinear(b);
}

export function contrast(a: [number, number, number], b: [number, number, number]): number {
  const la = luminance(a);
  const lb = luminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

// --- clustering --------------------------------------------------------------------------------

const dist2 = (p: Lab, q: Lab): number => (p[0] - q[0]) ** 2 + (p[1] - q[1]) ** 2 + (p[2] - q[2]) ** 2;

interface Cluster {
  centre: Lab;
  share: number;
}

/**
 * k-means with a fixed start (farthest-first from the average colour), so the same cover always gives
 * the same clusters.
 */
export function cluster(points: Lab[], k = K): Cluster[] {
  const n = points.length;
  if (n === 0) return [];
  const mean: Lab = [0, 0, 0];
  for (const p of points) {
    mean[0] += p[0] / n;
    mean[1] += p[1] / n;
    mean[2] += p[2] / n;
  }
  // Start from the point farthest from the average, then keep adding the point farthest from all chosen.
  const centres: Lab[] = [];
  let farthest = points[0];
  for (const p of points) if (dist2(p, mean) > dist2(farthest, mean)) farthest = p;
  centres.push([...farthest] as Lab);
  while (centres.length < Math.min(k, n)) {
    let best = points[0];
    let bestD = -1;
    for (const p of points) {
      const d = Math.min(...centres.map((c) => dist2(p, c)));
      if (d > bestD) {
        bestD = d;
        best = p;
      }
    }
    if (bestD <= 1e-9) break; // every remaining point already sits on a centre
    centres.push([...best] as Lab);
  }

  const owner = new Array<number>(n).fill(0);
  for (let it = 0; it < ITERATIONS; it++) {
    const sums = centres.map(() => [0, 0, 0, 0]);
    for (let i = 0; i < n; i++) {
      let c = 0;
      let cd = Infinity;
      for (let j = 0; j < centres.length; j++) {
        const d = dist2(points[i], centres[j]);
        if (d < cd) {
          cd = d;
          c = j;
        }
      }
      owner[i] = c;
      sums[c][0] += points[i][0];
      sums[c][1] += points[i][1];
      sums[c][2] += points[i][2];
      sums[c][3]++;
    }
    for (let j = 0; j < centres.length; j++) {
      if (sums[j][3] > 0) centres[j] = [sums[j][0] / sums[j][3], sums[j][1] / sums[j][3], sums[j][2] / sums[j][3]];
    }
  }
  const counts = new Array<number>(centres.length).fill(0);
  for (const o of owner) counts[o]++;
  return centres.map((centre, j) => ({ centre, share: counts[j] / n })).filter((c) => c.share > 0);
}

// --- choosing ---------------------------------------------------------------------------------

const chromaOf = (c: Lab): number => Math.hypot(c[1], c[2]);
const hueOf = (c: Lab): number => ((Math.atan2(c[2], c[1]) * 180) / Math.PI + 360) % 360;

/** The cluster that stands for the cover, or null when the cover has no real colour. */
export function chooseCluster(clusters: Cluster[]): Cluster | null {
  const usable = clusters.filter(
    (c) => c.share >= MIN_SHARE && c.centre[0] >= MIN_L && c.centre[0] <= MAX_L && chromaOf(c.centre) >= MIN_CHROMA,
  );
  if (usable.length === 0) return null;
  // Presence times vividness: a big cluster wins unless it is clearly duller than the others.
  const score = (c: Cluster): number => c.share * (0.3 + 0.7 * Math.min(1, chromaOf(c.centre) / VIVID));
  let best = usable[0];
  for (const c of usable) if (score(c) > score(best)) best = c;
  // A dull cover: reach for the most colourful cluster that still has some presence.
  if (chromaOf(best.centre) < DULL) {
    const lively = usable.filter((c) => chromaOf(c.centre) >= 0.1);
    for (const c of lively) if (chromaOf(c.centre) > chromaOf(best.centre) && c.share >= 0.03) best = c;
  }
  return best;
}

/** Accent and base for the chosen colour; the accent is lifted until it reads on the base. */
export function coloursFor(centre: Lab): CoverColours {
  const hue = hueOf(centre);
  const chroma = chromaOf(centre);
  const base = oklchToRgb(0.26, Math.min(0.12, Math.max(0.05, chroma * 0.6)), hue);
  const accentChroma = Math.min(0.19, Math.max(0.1, chroma));
  let L = 0.8;
  let accent = oklchToRgb(L, accentChroma, hue);
  while (contrast(accent, base) < MIN_CONTRAST && L < 0.97) {
    L += 0.02;
    accent = oklchToRgb(L, accentChroma, hue);
  }
  return { accent: css(accent), base: css(base) };
}

/** Pure part. `data` is RGBA like `ImageData.data`. Null: the cover has no usable colour. */
export function coloursFromPixels(data: ArrayLike<number>): CoverColours | null {
  const points: Lab[] = [];
  for (let i = 0; i + 3 < data.length; i += 4) {
    if (data[i + 3] < 200) continue;
    points.push(rgbToOklab(data[i], data[i + 1], data[i + 2]));
  }
  const chosen = chooseCluster(cluster(points));
  return chosen ? coloursFor(chosen.centre) : null;
}

const SIZE = 32;

/** Load the image and compute its colours. Null if it can't be read or has no colour. */
export function loadAccent(src: string): Promise<CoverColours | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      try {
        const canvas = document.createElement("canvas");
        canvas.width = SIZE;
        canvas.height = SIZE;
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        if (!ctx) return resolve(null);
        ctx.drawImage(img, 0, 0, SIZE, SIZE);
        resolve(coloursFromPixels(ctx.getImageData(0, 0, SIZE, SIZE).data));
      } catch {
        resolve(null);
      }
    };
    img.onerror = () => resolve(null);
    img.src = src;
  });
}
