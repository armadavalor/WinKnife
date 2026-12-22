import type {CSSProperties, ReactNode} from "react";
import {Freeze, interpolate, OffthreadVideo, staticFile, useCurrentFrame} from "remotion";
import {clamp} from "./theme";

export type Clip = {file: string; width: number; height: number; frames: number; marks: Record<string, number>; track: number[][]};

const SHADOW = "0 40px 90px #0009, 0 8px 24px #0006";

/** The Windows arrow, drawn at the same size at any zoom. Its tip is at 0,0. */
export const Cursor = ({x, y, down, opacity = 1}: {x: number; y: number; down: boolean; opacity?: number}) => (
  <svg width="44" height="60" viewBox="0 0 22 30" style={{position: "absolute", left: x - 4, top: y - 4, opacity, scale: down ? "0.86" : "1", transformOrigin: "4px 4px", filter: "drop-shadow(0 4px 6px #0008)"}}>
    <path d="M2 2 V22.5 L7 17.8 L10.3 25.6 L13.9 24.1 L10.6 16.5 H17.4 Z" fill="#fff" stroke="#111" strokeWidth="1.5" strokeLinejoin="round" />
  </svg>
);

/**
 * A recorded piece of the real UI. `at` is the film frame its first frame
 * plays on; it holds its last frame. The pointer comes from the recording.
 */
export const Take = ({clip, at = 0, zoom, x, y, radius = 14, solid, pointer = true, style, children}: {
  clip: Clip;
  at?: number;
  zoom: number;
  x: number;
  y: number;
  radius?: number;
  /** Opaque takes get a border and a shadow; see-through ones bring their own cards. */
  solid?: boolean;
  pointer?: boolean;
  style?: CSSProperties;
  children?: ReactNode;
}) => {
  const frame = Math.max(0, Math.min(clip.frames - 1, useCurrentFrame() - at));
  const [px, py, down] = clip.track[frame];
  return (
    <div style={{position: "absolute", left: x, top: y, width: clip.width * zoom, height: clip.height * zoom, ...style}}>
      <div style={{position: "absolute", inset: 0, overflow: "hidden", borderRadius: solid ? radius * zoom : 0, boxShadow: solid ? SHADOW : undefined, outline: solid ? "1px solid #ffffff1c" : undefined}}>
        <Freeze frame={frame}>
          <OffthreadVideo src={staticFile(clip.file)} transparent={!solid} muted style={{width: "100%", height: "100%"}} />
        </Freeze>
      </div>
      {children}
      {pointer ? <Cursor x={px * zoom} y={py * zoom} down={down === 1} /> : null}
    </div>
  );
};

/** Lines of a headline that rise out of their own baseline and leave the same way. */
export const Headline = ({lines, from, to, x, y, size = 112}: {lines: string[]; from: number; to: number; x: number; y: number; size?: number}) => {
  const frame = useCurrentFrame();
  if (frame < from || frame > to + 20) return null;
  return (
    <div style={{position: "absolute", left: x, top: y, fontFamily: "'Archivo Variable', sans-serif", fontWeight: 680, fontStretch: "108%", fontSize: size, lineHeight: 1.04, letterSpacing: "-0.028em", color: "#f4ead0"}}>
      {lines.map((line, i) => {
        const up = interpolate(frame, [from + i * 4, from + i * 4 + 26], [112, 0], {...clamp, easing: (t) => 1 - (1 - t) ** 4});
        const out = interpolate(frame, [to + i * 2, to + i * 2 + 14], [0, -112], {...clamp, easing: (t) => t ** 3});
        return (
          <div key={line} style={{overflow: "hidden", padding: "0.02em 0.06em 0.16em", margin: "-0.02em -0.06em -0.16em"}}>
            <div style={{translate: `0 ${up + out}%`, whiteSpace: "nowrap"}}>{line}</div>
          </div>
        );
      })}
    </div>
  );
};
