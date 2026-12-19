import { drawLemon } from "./lemon";
import { rng } from "./rng";
import type { Game, Palette, Phase } from "./types";

const BAR_X = 30;
const BAR_W = 300;
const BAR_Y = 62;
const BAR_H = 18;

/** Zest: a needle sweeps the bar; click when it is over the green zone. The zone shrinks every round. */
export class Zest implements Game {
  readonly id = "zest" as const;
  readonly name = "Zest";
  readonly w = 360;
  readonly h = 120;
  phase: Phase = "ready";
  score = 0;
  private rand = rng(1);
  /** Needle position 0..1 and its direction. */
  private p = 0;
  private dir = 1;
  private c = 0.5;
  private zw = 0.22;
  private pulse = 0;

  reset(seed: number) {
    this.rand = rng(seed);
    this.phase = "ready";
    this.score = 0;
    this.p = 0;
    this.dir = 1;
    this.pulse = 0;
    this.zone();
  }

  private zone() {
    this.zw = Math.max(0.06, 0.22 * Math.pow(0.9, this.score));
    this.c = this.zw / 2 + this.rand() * (1 - this.zw);
  }

  private speed() {
    return Math.min(1.8, 0.9 + this.score * 0.07);
  }

  /** Is the needle inside the zone right now? */
  inZone(): boolean {
    return Math.abs(this.p - this.c) <= this.zw / 2;
  }

  press() {
    if (this.phase === "ready") {
      this.phase = "running";
      return;
    }
    if (this.phase !== "running") return;
    if (this.inZone()) {
      this.score++;
      this.pulse = 1;
      this.zone();
    } else {
      this.phase = "over";
    }
  }

  step(dt: number) {
    if (this.phase !== "running") return;
    this.p += this.dir * this.speed() * dt;
    if (this.p > 1) {
      this.p = 1;
      this.dir = -1;
    } else if (this.p < 0) {
      this.p = 0;
      this.dir = 1;
    }
    this.pulse = Math.max(0, this.pulse - dt * 4);
  }

  draw(ctx: CanvasRenderingContext2D, pal: Palette) {
    ctx.fillStyle = pal.fg(0.05);
    ctx.fillRect(0, 0, this.w, this.h);
    ctx.fillStyle = pal.fg(0.14);
    ctx.beginPath();
    ctx.roundRect(BAR_X, BAR_Y, BAR_W, BAR_H, 9);
    ctx.fill();
    // The zone.
    ctx.fillStyle = pal.accent;
    ctx.beginPath();
    ctx.roundRect(BAR_X + (this.c - this.zw / 2) * BAR_W, BAR_Y, Math.max(6, this.zw * BAR_W), BAR_H, 9);
    ctx.fill();
    // The needle with the lemon on it.
    const nx = BAR_X + this.p * BAR_W;
    ctx.fillStyle = pal.fg(0.95);
    ctx.fillRect(nx - 1.5, BAR_Y - 8, 3, BAR_H + 16);
    drawLemon(ctx, pal, nx, BAR_Y - 16, 8 + this.pulse * 3, this.p * 6);
  }
}
