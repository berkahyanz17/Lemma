import { useEffect, useRef, useState, type CSSProperties } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { BgFit, Settings } from "../lib/types";

const VIDEO = /\.(mp4|m4v|webm|mov|ogv)$/i;

/** The animated background of the full-screen lyrics: a video (looping, silent) or a picture / GIF from the
 *  user's own file, drawn behind everything, with opacity, darkening, blur and the fit from the settings.
 *  The video pauses while the song is paused. A file that can't be played just shows nothing. */
export function FullBackground({ settings, playing }: { settings: Settings; playing: boolean }) {
  const file = settings.bgFile;
  const video = useRef<HTMLVideoElement>(null);
  const [broken, setBroken] = useState(false);

  useEffect(() => setBroken(false), [file]);
  useEffect(() => {
    const v = video.current;
    if (!v) return;
    if (playing) void v.play().catch(() => {});
    else v.pause();
  }, [playing, file, broken]);

  if (!file || broken) return null;
  const src = convertFileSrc(file);
  const FITS: Record<BgFit, CSSProperties["objectFit"]> = { fill: "cover", fit: "contain", stretch: "fill", center: "none" };
  const fit = FITS[settings.bgFit] ?? "cover";
  const media = {
    className: "fl-bg-media",
    style: {
      objectFit: fit,
      opacity: settings.bgOpacity / 100,
      filter: settings.bgBlur > 0 ? `blur(${settings.bgBlur}px)` : undefined,
      // A blurred edge fades to the page colour; growing the picture a little hides that.
      transform: settings.bgBlur > 0 ? `scale(${1 + settings.bgBlur / 200})` : undefined,
    } satisfies CSSProperties,
    onError: () => setBroken(true),
  };
  return (
    <div className="fl-bg" aria-hidden>
      {VIDEO.test(file) ? (
        <video ref={video} src={src} autoPlay loop muted playsInline {...media} />
      ) : (
        <img src={src} alt="" {...media} />
      )}
      <div className="fl-bg-dim" style={{ opacity: settings.bgDim / 100 }} />
    </div>
  );
}
