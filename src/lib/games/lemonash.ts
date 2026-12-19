import { drawLemon } from "./lemon";
import { rng } from "./rng";
import type { Game, Palette, Phase } from "./types";

interface Hazard {
  x: number;
  w: number;
  h: number;
  block: boolean;
}

const GROUND = 26;
const PX = 70;
const R = 11;
const GRAVITY = 1900;
const JUMP = 560;

/** Lemonash: the lemon runs by itself, a click jumps over the spikes. Every song has its own level. */
export class Lemonash implements Game {
  readonly id = "lemonash" as const;
  readonly name = "Lemonash";
  readonly w = 420;
  readonly h = 150;
  phase: Phase = "ready";
  score = 0;
  private rand = rng(1);
  /** Height of the lemon's feet above the ground, and its upward speed. */
  private y = 0;
  private vy = 0;
  private dist = 0;
  private speed = 210;
  private hazards: Hazard[] = [];
  private nextX = 0;
  private spin = 0;

  reset(seed: number) {
    this.rand = rng(seed);
    this.phase = "ready";
    this.score = 0;
    this.y = 0;
    this.vy = 0;
    this.dist = 0;
    this.speed = 210;
    this.hazards = [];
    this.spin = 0;
    this.nextX = this.w + 80;
    this.fill();
  }

  private fill() {
    while (this.nextX < this.w + 220) this.spawn();
  }

  private spawn() {
    const k = this.rand();
    const hz: Hazard = k < 0.45 ? { x: this.nextX, w: 22, h: 24, block: false } : k < 0.75 ? { x: this.nextX, w: 44, h: 24, block: false } : { x: this.nextX, w: 26, h: 26, block: true };
    this.hazards.push(hz);
    // The gap always leaves room to land and jump again at the current speed.
    this.nextX = hz.x + hz.w + this.speed * 0.62 + 30 + this.rand() * 90;
  }

  press() {
    if (this.phase === "ready") this.phase = "running";
    if (this.phase === "running" && this.y === 0) this.vy = JUMP;
  }

  step(dt: number) {
    if (this.phase !== "running") return;
    this.speed = Math.min(320, 210 + this.score * 0.35);
    const dx = this.speed * dt;
    this.dist += dx;
    this.score = Math.floor(this.dist / 10);
    this.nextX -= dx;
    for (const h of this.hazards) h.x -= dx;
    this.hazards = this.hazards.filter((h) => h.x + h.w > -10);
    this.fill();
    if (this.y > 0 || this.vy > 0) {
      this.vy -= GRAVITY * dt;
      this.y += this.vy * dt;
      this.spin += dt * 9;
      if (this.y <= 0) {
        this.y = 0;
        this.vy = 0;
        this.spin = 0;
      }
    }
    if (this.hits()) this.phase = "over";
  }

  /** The lemon's box against each hazard's (a little smaller than it looks, so a graze is forgiven). */
  hits(): boolean {
    const x1 = PX - 8;
    const x2 = PX + 8;
    const y1 = this.y + 3;
    for (const h of this.hazards) {
      const inset = h.block ? 2 : 5;
      const top = h.block ? h.h : h.h * 0.75;
      if (x1 < h.x + h.w - inset && x2 > h.x + inset && y1 < top) return true;
    }
    return false;
  }

  draw(ctx: CanvasRenderingContext2D, pal: Palette) {
    const gy = this.h - GROUND;
    ctx.fillStyle = pal.fg(0.05);
    ctx.fillRect(0, 0, this.w, this.h);
    ctx.strokeStyle = pal.fg(0.4);
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(0, gy);
    ctx.lineTo(this.w, gy);
    ctx.stroke();
    // Dashes under the ground line give the feeling of speed.
    ctx.strokeStyle = pal.fg(0.18);
    ctx.lineWidth = 2;
    const off = this.dist % 40;
    for (let x = -off; x < this.w; x += 40) {
      ctx.beginPath();
      ctx.moveTo(x, gy + 9);
      ctx.lineTo(x + 16, gy + 9);
      ctx.stroke();
    }
    ctx.fillStyle = pal.fg(0.9);
    for (const h of this.hazards) {
      if (h.block) {
        ctx.fillRect(h.x, gy - h.h, h.w, h.h);
      } else {
        const n = Math.round(h.w / 22);
        const sw = h.w / n;
        for (let i = 0; i < n; i++) {
          ctx.beginPath();
          ctx.moveTo(h.x + i * sw, gy);
          ctx.lineTo(h.x + i * sw + sw / 2, gy - h.h);
          ctx.lineTo(h.x + (i + 1) * sw, gy);
          ctx.closePath();
          ctx.fill();
        }
      }
    }
    drawLemon(ctx, pal, PX, gy - this.y - R, R, this.spin);
  }
}
