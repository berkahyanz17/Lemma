import { useEffect, useRef, useState, type CSSProperties } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { BgFit, Settings } from "../lib/types";

const VIDEO = /\.(mp4|m4v|webm|mov|ogv)$/i;
/** WebKitGTK (Linux) cannot play video from the asset protocol (WebKit bug 146351), so there the file is
 *  read into memory first. Larger videos are left out. */
const FROM_MEMORY = !navigator.userAgent.includes("Windows");
const MEMORY_LIMIT = 300 * 1024 * 1024;

/** The URL a `<video>` can play for `src`; null while loading. `failed` is called if it can't be read. */
function useVideoSource(src: string | null, failed: () => void): string | null {
  const [loaded, setLoaded] = useState<{ src: string; url: string } | null>(null);
  useEffect(() => {
    if (!src || !FROM_MEMORY) return;
    const abort = new AbortController();
    let url = "";
    void (async () => {
      try {
        const res = await fetch(src, { signal: abort.signal });
        if (!res.ok || Number(res.headers.get("content-length")) > MEMORY_LIMIT) {
          abort.abort();
          failed();
          return;
        }
        const blob = await res.blob();
        if (abort.signal.aborted) return;
        if (blob.size > MEMORY_LIMIT) return failed();
        url = URL.createObjectURL(blob);
        setLoaded({ src, url });
      } catch {
        if (!abort.signal.aborted) failed();
      }
    })();
    return () => {
      abort.abort();
      if (url) URL.revokeObjectURL(url);
    };
  }, [src]);
  if (!FROM_MEMORY) return src;
  return loaded && loaded.src === src ? loaded.url : null;
}

/** The animated background of the full-screen lyrics: a video (looping, silent) or a picture / GIF from the
 *  user's own file, drawn behind everything, with opacity, darkening, blur and the fit from the settings.
 *  The video pauses while the song is paused. A file that can't be played just shows nothing. */
export function FullBackground({ settings, playing }: { settings: Settings; playing: boolean }) {
  const file = settings.bgFile;
  const video = useRef<HTMLVideoElement>(null);
  const [broken, setBroken] = useState(false);

  useEffect(() => setBroken(false), [file]);
  const isVideo = !!file && VIDEO.test(file);
  const videoSrc = useVideoSource(isVideo ? convertFileSrc(file) : null, () => setBroken(true));
  useEffect(() => {
    const v = video.current;
    if (!v) return;
    if (playing) void v.play().catch(() => {});
    else v.pause();
  }, [playing, file, broken, videoSrc]);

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
      {isVideo ? (
        videoSrc && <video ref={video} src={videoSrc} autoPlay loop muted playsInline {...media} />
      ) : (
        <img src={src} alt="" {...media} />
      )}
      <div className="fl-bg-dim" style={{ opacity: settings.bgDim / 100 }} />
    </div>
  );
}
