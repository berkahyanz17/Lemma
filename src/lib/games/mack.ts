import { rng } from "./rng";
import type { Game, Palette, Phase } from "./types";

interface Block {
  x: number;
  w: number;
}

const BH = 16;
const BASE_W = 100;
/** Free space left and right (the island's corners are round) and under the floor line. */
const MARGIN = 20;
const FLOOR = 30;
/** The sliding block never goes above this line: the score row is up there. */
const CEILING = 58;
const PERFECT = 3;

/** Mack: a block slides across; a click drops it on the tower, and what hangs over is cut off. */
export class Mack implements Game {
  readonly id = "mack" as const;
  readonly name = "Mack";
  readonly w = 240;
  readonly h = 230;
  phase: Phase = "ready";
  score = 0;
  private rand = rng(1);
  private blocks: Block[] = [];
  /** The sliding block's left edge, width and direction. */
  private mx = 0;
  private mw = BASE_W;
  private dir = 1;
  private cam = 0;
  private flash = 0;

  reset(seed: number) {
    this.rand = rng(seed);
    this.phase = "ready";
    this.score = 0;
    this.blocks = [{ x: (this.w - BASE_W) / 2, w: BASE_W }];
    this.cam = 0;
    this.flash = 0;
    this.next(this.rand() < 0.5 ? 1 : -1);
  }

  private next(dir: number) {
    const top = this.blocks[this.blocks.length - 1];
    this.mw = top.w;
    this.dir = dir;
    this.mx = dir > 0 ? MARGIN : this.w - MARGIN - this.mw;
  }

  private speed() {
    return Math.min(260, 110 + this.score * 5);
  }

  press() {
    if (this.phase === "ready") {
      this.phase = "running";
      return;
    }
    if (this.phase !== "running") return;
    const top = this.blocks[this.blocks.length - 1];
    const left = Math.max(this.mx, top.x);
    const right = Math.min(this.mx + this.mw, top.x + top.w);
    if (right - left < 3) {
      this.phase = "over";
      return;
    }
    const perfect = Math.abs(this.mx - top.x) <= PERFECT;
    this.blocks.push(perfect ? { x: top.x, w: top.w } : { x: left, w: right - left });
    this.flash = perfect ? 1 : 0;
    this.score++;
    this.next(-this.dir);
  }

  step(dt: number) {
    if (this.phase !== "running") return;
    this.mx += this.dir * this.speed() * dt;
    const max = this.w - MARGIN - this.mw;
    if (this.mx > max) {
      this.mx = max;
      this.dir = -1;
    } else if (this.mx < MARGIN) {
      this.mx = MARGIN;
      this.dir = 1;
    }
    // The view climbs with the tower so the top stays in sight.
    const want = Math.max(0, (this.blocks.length + 1) * BH - (this.h - FLOOR - CEILING));
    this.cam += (want - this.cam) * Math.min(1, dt * 6);
    this.flash = Math.max(0, this.flash - dt * 3);
  }

  draw(ctx: CanvasRenderingContext2D, pal: Palette) {
    ctx.fillStyle = pal.fg(0.05);
    ctx.fillRect(0, 0, this.w, this.h);
    const base = this.h - FLOOR + this.cam;
    ctx.fillStyle = pal.fg(0.3);
    ctx.fillRect(MARGIN - 6, this.h - FLOOR + this.cam, this.w - 2 * MARGIN + 12, 3);
    this.blocks.forEach((b, i) => {
      ctx.fillStyle = i % 2 ? pal.lemon : pal.lemonDark;
      ctx.fillRect(b.x, base - (i + 1) * BH, b.w, BH - 1);
    });
    const y = base - (this.blocks.length + 1) * BH;
    ctx.fillStyle = pal.lemon;
    ctx.fillRect(this.mx, y, this.mw, BH - 1);
    if (this.flash > 0) {
      ctx.strokeStyle = pal.fg(this.flash);
      ctx.lineWidth = 2;
      const t = this.blocks[this.blocks.length - 1];
      ctx.strokeRect(t.x - 1, base - this.blocks.length * BH - 1, t.w + 2, BH + 1);
    }
  }
}
