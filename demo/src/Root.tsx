import {Composition} from "remotion";
import {Demo, DURATION} from "./Demo";
import {FPS, H, W} from "./theme";

export const Root = () => (
  <Composition id="Demo" component={Demo} durationInFrames={DURATION} fps={FPS} width={W} height={H} />
);
