import type {CSSProperties, ReactNode} from "react";
import {Freeze, interpolate, OffthreadVideo, staticFile, useCurrentFrame} from "remotion";
import {arrive, clamp, CREAM, FONT, H, leave} from "./theme";

export type Clip = {file: string; width: number; height: number; frames: number; marks: Record<string, number>; track: number[][]};

export const SHADOW = "0 40px 90px #0008, 0 8px 24px #0006";
const EXIT = 16;

/** The Windows arrow, drawn at the same size at any zoom. Its tip is at x, y. */
export const Cursor = ({x, y, down}: {x: number; y: number; down: boolean}) => (
  <svg width="52" height="71" viewBox="0 0 22 30" style={{position: "absolute", left: x - 5, top: y - 5, scale: down ? "0.84" : "1", transformOrigin: "5px 5px", filter: "drop-shadow(0 4px 6px #0008)"}}>
    <path d="M2 2 V22.5 L7 17.8 L10.3 25.6 L13.9 24.1 L10.6 16.5 H17.4 Z" fill="#fff" stroke="#111" strokeWidth="1.5" strokeLinejoin="round" />
  </svg>
);

/** Comes up from below the frame at `from`, leaves over the top so that it is gone at `to`. */
export const Rise = ({from, to = Infinity, distance = H, children}: {from: number; to?: number; distance?: number; children: ReactNode}) => {
  const frame = useCurrentFrame();
  if (frame < from || frame >= to) return null;
  const y = interpolate(frame, [from, from + 34], [distance, 0], {...clamp, easing: arrive})
    + (to === Infinity ? 0 : interpolate(frame, [to - EXIT, to], [0, -distance], {...clamp, easing: leave}));
  return <div style={{position: "absolute", inset: 0, translate: `0 ${y}px`}}>{children}</div>;
};

/**
 * A recorded piece of the real UI. It starts on film frame `at`, at frame `skip`
 * of the recording, and holds its last frame.
 */
export const Take = ({clip, at = 0, skip = 0, rate = 1, zoom, x, y, solid, style}: {
  clip: Clip;
  at?: number;
  skip?: number;
  rate?: number;
  zoom: number;
  x: number;
  y: number;
  /** Opaque takes get a border and a shadow; see-through ones bring their own cards. */
  solid?: boolean;
  style?: CSSProperties;
}) => {
  const frame = Math.max(0, Math.min(clip.frames - 1, Math.round((useCurrentFrame() - at) * rate) + skip));
  const [px, py, down] = clip.track[frame];
  return (
    <div style={{position: "absolute", left: x, top: y, width: clip.width * zoom, height: clip.height * zoom, ...style}}>
      <div style={{position: "absolute", inset: 0, overflow: "hidden", borderRadius: (solid ? 14 : 12) * zoom, ...(solid ? {boxShadow: SHADOW, outline: "2px solid #ffffff1f"} : {})}}>
        <Freeze frame={frame}>
          <OffthreadVideo src={staticFile(clip.file)} transparent={!solid} muted style={{width: "100%", height: "100%"}} />
        </Freeze>
      </div>
      <Cursor x={px * zoom} y={py * zoom} down={down === 1} />
    </div>
  );
};

/** Lines that rise out of their own baseline at `from` and have left by `to`. */
export const Headline = ({lines, from, to, x, y, size = 116}: {lines: string[]; from: number; to: number; x: number; y: number; size?: number}) => {
  const frame = useCurrentFrame();
  if (frame < from || frame >= to) return null;
  return (
    <div style={{position: "absolute", left: x, top: y, fontFamily: FONT, fontWeight: 700, fontSize: size, lineHeight: 1.02, letterSpacing: "-0.03em", color: CREAM, textShadow: "0 2px 14px #07142bb0"}}>
      {lines.map((line, i) => {
        const up = interpolate(frame, [from + i * 4, from + i * 4 + 28], [115, 0], {...clamp, easing: arrive});
        const out = interpolate(frame, [to - 14, to], [0, -115], {...clamp, easing: leave});
        return (
          <div key={line} style={{overflow: "hidden", padding: "0.02em 0.06em 0.2em", margin: "-0.02em -0.06em -0.2em"}}>
            <div style={{translate: `0 ${up + out}%`, whiteSpace: "nowrap"}}>{line}</div>
          </div>
        );
      })}
    </div>
  );
};
