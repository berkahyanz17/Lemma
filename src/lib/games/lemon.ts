import type { Palette } from "./types";

/** The lemon every game uses as its player: a yellow disc with a rim, a highlight and a tiny leaf. */
export function drawLemon(ctx: CanvasRenderingContext2D, pal: Palette, x: number, y: number, r: number, angle = 0) {
  ctx.save();
  ctx.translate(x, y);
  ctx.rotate(angle);
  ctx.beginPath();
  ctx.arc(0, 0, r, 0, Math.PI * 2);
  ctx.fillStyle = pal.lemon;
  ctx.fill();
  ctx.lineWidth = 1.5;
  ctx.strokeStyle = pal.lemonDark;
  ctx.stroke();
  ctx.beginPath();
  ctx.arc(-r * 0.3, -r * 0.3, r * 0.28, 0, Math.PI * 2);
  ctx.fillStyle = "rgba(255,255,255,0.55)";
  ctx.fill();
  ctx.beginPath();
  ctx.ellipse(r * 0.55, -r * 0.85, r * 0.32, r * 0.16, -0.6, 0, Math.PI * 2);
  ctx.fillStyle = "#6aa84f";
  ctx.fill();
  ctx.restore();
}
