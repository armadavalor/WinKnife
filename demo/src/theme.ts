import {Easing} from "remotion";

export const FPS = 60;
export const W = 1920;
export const H = 1080;

/** Cloud cream from the engraved sky; the headline colour. */
export const CREAM = "#f4ead0";
export const TEAL = "#19c3d6";
export const FONT = "'Archivo Variable', sans-serif";
export const UI_FONT = "Segoe UI, system-ui, sans-serif";

export const clamp = {extrapolateLeft: "clamp", extrapolateRight: "clamp"} as const;
/** Things that arrive: fast in, long settle. */
export const arrive = Easing.bezier(0.16, 1, 0.3, 1);
/** Things that leave: they pick up speed. */
export const leave = Easing.bezier(0.6, 0, 0.9, 0.3);
/** Camera moves. */
export const glide = Easing.bezier(0.65, 0, 0.25, 1);
