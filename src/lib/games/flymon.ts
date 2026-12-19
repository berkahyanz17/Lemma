import { drawLemon } from "./lemon";
import { rng } from "./rng";
import type { Game, Palette, Phase } from "./types";

interface Pipe {
  x: number;
  gapY: number;
  passed: boolean;
}

const PX = 70;
const R = 10;
const GRAVITY = 1500;
const FLAP = 360;
const GAP = 90;
const PIPE_W = 36;
const SPEED = 120;
const SPACING = 150;

/** Flymon: the lemon falls, a click flaps it up; fly through the gaps. */
export class Flymon implements Game {
  readonly id = "flymon" as const;
  readonly name = "Flymon";
  readonly w = 260;
  readonly h = 220;
  phase: Phase = "ready";
  score = 0;
  private rand = rng(1);
  private y = 110;
  private vy = 0;
  private pipes: Pipe[] = [];
  private nextX = 0;

  reset(seed: number) {
    this.rand = rng(seed);
    this.phase = "ready";
    this.score = 0;
    this.y = this.h / 2;
    this.vy = 0;
    this.pipes = [];
    this.nextX = this.w + 60;
    this.fill();
  }

  private fill() {
    while (this.nextX < this.w + 120) {
      const lo = GAP / 2 + 16;
      const hi = this.h - GAP / 2 - 16;
      this.pipes.push({ x: this.nextX, gapY: lo + this.rand() * (hi - lo), passed: false });
      this.nextX += SPACING;
    }
  }

  press() {
    if (this.phase === "ready") this.phase = "running";
    if (this.phase === "running") this.vy = -FLAP;
  }

  step(dt: number) {
    if (this.phase !== "running") return;
    this.vy += GRAVITY * dt;
    this.y += this.vy * dt;
    const dx = SPEED * dt;
    this.nextX -= dx;
    for (const p of this.pipes) {
      p.x -= dx;
      if (!p.passed && p.x + PIPE_W < PX - R) {
        p.passed = true;
        this.score++;
      }
    }
    this.pipes = this.pipes.filter((p) => p.x + PIPE_W > -10);
    this.fill();
    if (this.hits()) this.phase = "over";
  }

  hits(): boolean {
    if (this.y - R < 0 || this.y + R > this.h) return true;
    for (const p of this.pipes) {
      if (PX + R - 2 > p.x && PX - R + 2 < p.x + PIPE_W) {
        if (this.y - R + 2 < p.gapY - GAP / 2 || this.y + R - 2 > p.gapY + GAP / 2) return true;
      }
    }
    return false;
  }

  draw(ctx: CanvasRenderingContext2D, pal: Palette) {
    ctx.fillStyle = pal.fg(0.05);
    ctx.fillRect(0, 0, this.w, this.h);
    ctx.fillStyle = pal.fg(0.85);
    for (const p of this.pipes) {
      ctx.fillRect(p.x, 0, PIPE_W, p.gapY - GAP / 2);
      ctx.fillRect(p.x, p.gapY + GAP / 2, PIPE_W, this.h - (p.gapY + GAP / 2));
      // The lips of the pipes, a little wider.
      ctx.fillRect(p.x - 3, p.gapY - GAP / 2 - 8, PIPE_W + 6, 8);
      ctx.fillRect(p.x - 3, p.gapY + GAP / 2, PIPE_W + 6, 8);
    }
    const bob = this.phase === "ready" ? Math.sin(performance.now() / 260) * 5 : 0;
    drawLemon(ctx, pal, PX, this.y + bob, R, Math.max(-0.5, Math.min(0.9, this.vy / 600)));
  }
}
