import {useLayoutEffect, useRef} from "react";
import {bakeEngraving, drawEngraving, engravingSize} from "../../src/lib/skyEngraving";
import {H, W} from "./theme";

// The app's own engraved sky, baked by the app's code. It stands still: a
// moving sky repaints the whole GIF on every frame.
const size = engravingSize(W, H);

export const Sky = () => {
  const ref = useRef<HTMLCanvasElement>(null);
  useLayoutEffect(() => {
    const ctx = ref.current?.getContext("2d");
    if (ctx) drawEngraving(ctx, bakeEngraving(ctx, size.width, size.height), 0);
  }, []);
  return <canvas ref={ref} width={size.width} height={size.height} style={{position: "absolute", width: W, height: H}} />;
};
