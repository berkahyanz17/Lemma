import { call } from "../lib/bridge";
import type { BgFit, Settings } from "../lib/types";

const FITS: { id: BgFit; label: string; hint: string }[] = [
  { id: "fill", label: "Fill", hint: "Cover the screen, crop the edges" },
  { id: "fit", label: "Fit", hint: "Show it all, with bars" },
  { id: "stretch", label: "Stretch", hint: "Match the screen, ignore proportions" },
  { id: "center", label: "Centre", hint: "Original size in the middle" },
];

const name = (p: string) => p.split(/[\\/]/).pop() ?? p;
const set = (key: string, value: number | string) => void call("bg_set", { key, value });

/** The settings of the animated background, a small panel in the full-screen window. Every change is live. */
export function BackgroundSetup({ settings, onClose }: { settings: Settings; onClose: () => void }) {
  const slider = (key: string, label: string, value: number, max: number, unit: string) => (
    <label className="bg-row">
      <span className="bg-label">{label}</span>
      <input type="range" min={0} max={max} value={value} onChange={(e) => set(key, Number(e.target.value))} />
      <span className="bg-val">
        {value}
        {unit}
      </span>
    </label>
  );
  return (
    <div className="bg-panel" role="dialog" aria-label="Background" onWheel={(e) => e.stopPropagation()}>
      <div className="bg-head">
        <span>Background</span>
        <button type="button" className="bg-x" onClick={onClose} aria-label="Close background settings">
          ×
        </button>
      </div>
      <div className="bg-file" title={settings.bgFile ?? ""}>
        {settings.bgFile ? name(settings.bgFile) : "No file chosen"}
      </div>
      <div className="bg-buttons">
        <button type="button" onClick={() => void call("bg_pick")}>
          {settings.bgFile ? "Change file..." : "Choose a video or picture..."}
        </button>
        {settings.bgFile && (
          <button type="button" onClick={() => void call("bg_clear")}>
            Remove
          </button>
        )}
      </div>
      {slider("opacity", "Opacity", settings.bgOpacity, 100, "%")}
      {slider("dim", "Shadow", settings.bgDim, 100, "%")}
      {slider("blur", "Blur", settings.bgBlur, 40, " px")}
      <div className="bg-fits" role="group" aria-label="How it fills the screen">
        {FITS.map((f) => (
          <button key={f.id} type="button" className={settings.bgFit === f.id ? "on" : ""} title={f.hint} onClick={() => set("fit", f.id)}>
            {f.label}
          </button>
        ))}
      </div>
      <div className="bg-note">mp4, webm, gif, png, jpg. The video is silent and loops.</div>
    </div>
  );
}
