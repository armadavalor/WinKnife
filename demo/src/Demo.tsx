import "@fontsource-variable/archivo/wght.css";
import type {ReactNode} from "react";
import {continueRender, delayRender, Img, interpolate, Sequence, staticFile, useCurrentFrame} from "remotion";
import brightness from "./clips/brightness.json";
import clean from "./clips/clean.json";
import dialog from "./clips/dialog.json";
import displays from "./clips/displays.json";
import drawer from "./clips/drawer.json";
import hero from "./clips/hero.json";
import map from "./clips/map.json";
import note from "./clips/note.json";
import taskbar from "./clips/taskbar.json";
import {KnifeLogo} from "./KnifeLogo";
import {Sky} from "./Sky";
import {Cursor, Headline, Rise, SHADOW, Take} from "./Take";
import {arrive, clamp, CREAM, FONT, glide, H, W} from "./theme";

const fonts = delayRender("fonts");
void document.fonts.load(`700 100px ${FONT}`).then(() => continueRender(fonts));

/** Where each shot starts. Shots overlap: one leaves while the next comes up. */
const CLEAN = 78;
const QUARANTINE = CLEAN + 164;
const MAP = QUARANTINE + 172;
const DESKTOP = MAP + 124;
const NOTES = DESKTOP + 232;
const END = NOTES + 232;
const END_LENGTH = 180;
export const DURATION = END + END_LENGTH;
const OVERLAP = 6;

const image = (name: string) => staticFile(`clips/${name}.png`);
const mix = (a: number, b: number, t: number) => a + (b - a) * t;

/** The dashboard fills the frame, so the film's sky is the app's backdrop. */
const Window = ({children}: {children?: ReactNode}) => (
  <div style={{position: "absolute", width: W, height: H}}>
    <Img src={image("dashboard")} style={{position: "absolute", width: W, height: H}} />
    {children}
  </div>
);

/** Opens on the whole app, then closes in on the button that starts a scan. */
const Dashboard = () => {
  const frame = useCurrentFrame();
  const push = interpolate(frame, [14, 58], [0, 1], {...clamp, easing: glide});
  return (
    <Rise from={-40} to={CLEAN + OVERLAP}>
      <div style={{position: "absolute", inset: 0, scale: mix(1, 1.34, push), transformOrigin: "1560px 60px"}}>
        <Window>
          <Take clip={hero} zoom={1.5} x={420} y={96} />
        </Window>
      </div>
    </Rise>
  );
};

const Clean = () => (
  <>
    <Headline lines={["Every", "finding", "has a", "reason."]} from={16} to={164} x={92} y={270} />
    <Rise from={0} to={164 + OVERLAP}>
      <Take clip={clean} at={8} rate={1.15} zoom={2.3} x={570} y={126} />
    </Rise>
  </>
);

const Quarantine = () => (
  <>
    <Headline lines={["Quarantine", "first."]} from={16} to={62} x={1230} y={400} />
    <Headline lines={["Restore", "in a click."]} from={74} to={172} x={1230} y={400} />
    <Rise from={0} to={60 + OVERLAP}>
      <Take clip={dialog} at={8} zoom={2.45} x={92} y={190} solid />
    </Rise>
    <Rise from={58} to={172 + OVERLAP}>
      <Take clip={drawer} at={58} skip={14} zoom={2.45} x={92} y={84} solid />
    </Rise>
  </>
);

const MAP_ZOOM = 1712 / map.width;
const DIVE = 66;

const DiskMap = () => {
  const frame = useCurrentFrame();
  const [bx, by, bw, bh] = map.blocks[0];
  const dive = interpolate(frame, [DIVE, DIVE + 26], [0, 1], {...clamp, easing: glide});
  const sx = map.width / bw;
  const sy = map.height / bh;
  const reach = interpolate(frame, [32, 58], [0, 1], {...clamp, easing: glide});
  const level = {position: "absolute", width: map.width, height: map.height} as const;
  return (
    <>
      <Headline lines={["See what fills your disk."]} from={16} to={124} x={104} y={56} size={104} />
      <Rise from={0} to={124 + OVERLAP}>
        <div style={{position: "absolute", left: 104, top: 188, width: map.width, scale: MAP_ZOOM, transformOrigin: "0 0"}}>
          <Img src={image(dive > 0.5 ? "map-inside-bar" : "map-bar")} style={{position: "absolute", width: map.bar[0], height: map.bar[1]}} />
          <div style={{...level, top: map.bar[1] + 10, overflow: "hidden", borderRadius: 10}}>
            {/* The camera goes into the block, and the block becomes the next level. */}
            <div style={{...level, transformOrigin: "0 0", transform: `scale(${mix(1, sx, dive)}, ${mix(1, sy, dive)}) translate(${-bx * dive}px, ${-by * dive}px)`}}>
              {map.blocks.map(([x, y, w, h], i) => {
                const pop = interpolate(frame, [8 + i * 3, 8 + i * 3 + 22], [0, 1], {...clamp, easing: arrive});
                return (
                  <div key={i} style={{position: "absolute", left: x, top: y, width: w, height: h, overflow: "hidden", scale: pop, opacity: i === 0 ? interpolate(dive, [0.6, 0.85], [1, 0], clamp) : 1 - dive}}>
                    <Img src={image("map")} style={{position: "absolute", left: -x, top: -y, width: map.width, height: map.height}} />
                  </div>
                );
              })}
              <Img src={image("map-inside")} style={{position: "absolute", left: bx, top: by, width: bw, height: bh, opacity: interpolate(dive, [0.15, 0.6], [0, 1], clamp)}} />
            </div>
          </div>
        </div>
        <Cursor x={mix(980, 420, reach)} y={mix(900, 720, reach)} down={frame >= DIVE - 6 && frame < DIVE} />
      </Rise>
    </>
  );
};

/** A drawn desktop taskbar, so that the style chosen in the app has something to change. */
const Taskbar = ({clear}: {clear: number}) => (
  <div style={{position: "absolute", left: 0, right: 0, bottom: 0, height: 92, display: "flex", alignItems: "center", justifyContent: "center", gap: 34, background: `rgba(16, 18, 24, ${1 - clear})`, borderTop: `2px solid rgba(255, 255, 255, ${0.1 * (1 - clear)})`, color: "#fff", fontFamily: "Segoe UI", fontSize: 25}}>
    <KnifeLogo size={54} open={1} />
    <svg width="54" height="54" viewBox="0 0 24 24"><path d="M2.5 6.5a2 2 0 0 1 2-2h4.6l2 2.3h8.4a2 2 0 0 1 2 2v8.7a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2z" fill="#f2c14e" /><path d="M2.5 10h19v7.5a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2z" fill="#ffdd86" /></svg>
    <svg width="54" height="54" viewBox="0 0 24 24"><rect x="3" y="3.5" width="18" height="17" rx="2.5" fill="#1f2937" stroke="#94a3b8" /><path d="m7 9 3 3-3 3m5 0h5" fill="none" stroke="#e2e8f0" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" /></svg>
    <svg width="54" height="54" viewBox="0 0 24 24"><path d="M4 3.5h16v12l-5 5H4z" fill="#f5e4a4" /><path d="M20 15.500h-5v5z" fill="#d9c26d" /><path d="M7 8h10M7 11.500h7" stroke="#5b4a16" strokeWidth="1.500" strokeLinecap="round" /></svg>
    <span style={{position: "absolute", right: 48, textShadow: "0 0 10px #000a"}}>10:24</span>
  </div>
);

const SWAP = [84, 158];
const CARD = {x: 592, zoom: 2};

const Desktop = () => {
  const frame = useCurrentFrame();
  const level = brightness.track[Math.max(0, Math.min(brightness.frames - 1, frame - 8 + 12))][3];
  const clear = interpolate(frame, [SWAP[1] + 32, SWAP[1] + 42], [0, 1], clamp);
  return (
    <>
      {/* The slider in the app dims the frame around it. */}
      <div style={{position: "absolute", inset: 0, background: "#04070f", opacity: frame < SWAP[0] + 20 ? interpolate(level, [20, 82], [0.72, 0], clamp) : 0}} />
      <Headline lines={["Your", "desktop,", "under", "control."]} from={16} to={232} x={92} y={250} size={110} />
      <Rise from={0} distance={120}><Taskbar clear={clear} /></Rise>
      <Rise from={0} to={SWAP[0] + OVERLAP}><Take clip={brightness} at={8} skip={12} zoom={CARD.zoom} x={CARD.x} y={140} solid /></Rise>
      <Rise from={SWAP[0]} to={SWAP[1] + OVERLAP}><Take clip={displays} at={SWAP[0]} zoom={CARD.zoom} x={CARD.x} y={160} solid /></Rise>
      <Rise from={SWAP[1]} to={232 + OVERLAP}><Take clip={taskbar} at={SWAP[1]} zoom={CARD.zoom} x={CARD.x} y={340} /></Rise>
    </>
  );
};

const Paper = ({name, x, y, zoom}: {name: string; x: number; y: number; zoom: number}) => (
  <Img src={image(name)} style={{position: "absolute", left: x, top: y, width: 300 * zoom, height: 250 * zoom, borderRadius: 8 * zoom, boxShadow: SHADOW}} />
);

const Notes = () => (
  <>
    <Headline lines={["Notes that", "do the math."]} from={16} to={232} x={92} y={110} />
    <Rise from={10} to={232 + OVERLAP}><Paper name="note-paint" x={92} y={440} zoom={1.75} /></Rise>
    <Rise from={0} to={232 + OVERLAP}>
      <Take clip={note} at={6} skip={24} rate={1.25} zoom={3.1} x={810} y={118} solid />
    </Rise>
  </>
);

const End = () => {
  const frame = useCurrentFrame();
  const open = interpolate(frame, [12, 40], [0, 1], {...clamp, easing: arrive});
  const edge = interpolate(frame, [26, 62], [-10, 110], {...clamp, easing: glide});
  const line = {position: "absolute", left: 0, right: 0, textAlign: "center", whiteSpace: "nowrap"} as const;
  const slogan = "Windows, sharpened.";
  return (
    <Rise from={0} to={END_LENGTH - 30}>
      <div style={{position: "absolute", left: W / 2 - 130, top: 190}}><KnifeLogo size={260} open={open} /></div>
      <div style={{position: "absolute", left: 0, right: 0, top: 510, height: 230, fontFamily: FONT, fontWeight: 760, fontSize: 178, letterSpacing: "-0.035em", lineHeight: 1.15, color: CREAM}}>
        {/* The sharp line replaces the soft one behind the edge that passes over it. */}
        <div style={{...line, filter: "blur(14px)", opacity: 0.75, clipPath: `inset(-20% 0 -20% ${edge}%)`}}>{slogan}</div>
        <div style={{...line, clipPath: `inset(-20% ${100 - edge}% -20% 0)`}}>{slogan}</div>
        <div style={{position: "absolute", top: -20, height: 250, left: `${edge}%`, width: 8, borderRadius: 4, background: "#fff", boxShadow: "0 0 50px 10px #bfe9ff", rotate: "12deg", opacity: edge > 2 && edge < 98 ? 1 : 0}} />
      </div>
      <div style={{...line, top: 770, fontFamily: FONT, fontWeight: 560, fontSize: 48, color: CREAM, opacity: interpolate(frame, [56, 72], [0, 1], clamp)}}>
        WinKnife. Free and open source.
      </div>
    </Rise>
  );
};

/** The dashboard is back in place on the last frame, so the film can start again. */
const Return = () => (
  <Rise from={END_LENGTH - 36}><Window><Take clip={hero} at={END + DURATION} zoom={1.5} x={420} y={96} /></Window></Rise>
);

const shots = [[CLEAN, Clean, 164], [QUARANTINE, Quarantine, 172], [MAP, DiskMap, 124], [DESKTOP, Desktop, 232], [NOTES, Notes, 232]] as const;

export const Demo = () => (
  <div style={{position: "absolute", inset: 0, overflow: "hidden", background: "#17355f"}}>
    <Sky />
    <Dashboard />
    {shots.map(([from, Shot, length]) => (
      <Sequence key={from} from={from} durationInFrames={length + OVERLAP} layout="none"><Shot /></Sequence>
    ))}
    <Sequence from={END} layout="none"><End /></Sequence>
    <Sequence from={END} layout="none"><Return /></Sequence>
  </div>
);
