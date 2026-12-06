/** Picks an accent colour for a cover: its dominant saturated hue, adjusted to read well on black. */

const BINS = 12;

/** Pure part, so it can be tested without a browser. `data` is RGBA like `ImageData.data`. */
export function accentFromPixels(data: ArrayLike<number>): string | null {
  const weight = new Array<number>(BINS).fill(0);
  const sum = Array.from({ length: BINS }, () => [0, 0, 0]);
  const pixels = Math.floor(data.length / 4);
  let counted = 0;

  for (let i = 0; i < pixels; i++) {
    const a = data[i * 4 + 3];
    if (a < 200) continue;
    const r = data[i * 4];
    const g = data[i * 4 + 1];
    const b = data[i * 4 + 2];
    const max = Math.max(r, g, b);
    const min = Math.min(r, g, b);
    const v = max / 255;
    const s = max === 0 ? 0 : (max - min) / max;
    counted++;
    if (s < 0.25 || v < 0.2) continue; // greys and near-blacks say nothing about the colour
    const hue = hueOf(r, g, b, max, min);
    const bin = Math.min(BINS - 1, Math.floor((hue / 360) * BINS));
    const w = s * v;
    weight[bin] += w;
    sum[bin][0] += r * w;
    sum[bin][1] += g * w;
    sum[bin][2] += b * w;
  }

  let best = 0;
  for (let i = 1; i < BINS; i++) if (weight[i] > weight[best]) best = i;
  // Nearly colourless cover (black and white, or tiny coloured speck): keep the default white.
  if (counted === 0 || weight[best] < counted * 0.03) return null;

  const r = sum[best][0] / weight[best];
  const g = sum[best][1] / weight[best];
  const b = sum[best][2] / weight[best];
  const [h, s] = hslOf(r, g, b);
  const sat = Math.min(0.9, Math.max(0.55, s));
  return `hsl(${Math.round(h)} ${Math.round(sat * 100)}% 68%)`;
}

function hueOf(r: number, g: number, b: number, max: number, min: number): number {
  const d = max - min;
  if (d === 0) return 0;
  let h: number;
  if (max === r) h = ((g - b) / d) % 6;
  else if (max === g) h = (b - r) / d + 2;
  else h = (r - g) / d + 4;
  h *= 60;
  return h < 0 ? h + 360 : h;
}

function hslOf(r: number, g: number, b: number): [number, number, number] {
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 510;
  const d = (max - min) / 255;
  const s = d === 0 ? 0 : d / (1 - Math.abs(2 * l - 1));
  return [hueOf(r, g, b, max, min), s, l];
}

const SIZE = 24;

/** Load the image and compute its accent. Null if it can't be read or has no colour. */
export function loadAccent(src: string): Promise<string | null> {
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
        resolve(accentFromPixels(ctx.getImageData(0, 0, SIZE, SIZE).data));
      } catch {
        resolve(null);
      }
    };
    img.onerror = () => resolve(null);
    img.src = src;
  });
}
