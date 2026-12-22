// The takes of the README film. `node capture/scenes.mjs` films all of them,
// `node capture/scenes.mjs note map` only those. See README.md.
import {readFileSync, writeFileSync} from "node:fs";
import {join} from "node:path";
import {squarify} from "../../src/lib/treemap/squarify.ts";
import {DEMO, film, open} from "./lib.mjs";

const PUBLIC = join(DEMO, "public/clips");
const GB = 1024 ** 3;
/** The app's own sky stays off: the film puts the cards on its sky. */
const NO_SKY = "canvas.fixed, .bg-grain { display: none !important } html, body { background: transparent !important }";
/** Only the page, `width` pixels wide, without the title bar and the sidebar. */
const page = (width) => `${NO_SKY} main { position: fixed !important; inset: 0 auto auto 0; width: ${width}px; height: 100vh; overflow: hidden !important } main > div { padding: 0 !important; margin: 0 !important; max-width: none !important }
  aside:has(nav), body > div > div > header, header[data-tauri-drag-region] { display: none !important }`;
const SOLID = {"winknife.panelOpacity": "94", "winknife.sidebarOpacity": "88"};
const pad = (b, n) => ({x: b.x - n, y: b.y - n, w: b.w + 2 * n, h: b.h + 2 * n});
const even = (b) => ({x: Math.round(b.x), y: Math.round(b.y), w: Math.round(b.w), h: Math.round(b.h)});

const takes = {
  /** The dashboard, as one see-through picture and a take of its first card. */
  async dashboard() {
    const p = await open("/dashboard", {width: 1280, height: 720, scale: 2.25, css: NO_SKY, storage: SOLID});
    await p.still(join(PUBLIC, "dashboard.png"), {transparent: true});
    const hero = even(await p.box("main .panel"));
    const f = await film(p, "hero", hero, {transparent: true});
    await f.place(hero.x + hero.w * 0.62, hero.y + hero.h * 0.98);
    await f.hold(20);
    await f.move(await p.box("button, a", "Scan for junk"), 40);
    await f.hold(6);
    f.mark("click");
    await f.down();
    await f.hold(6);
    f.save();
    await p.close();
  },

  /** Scan, results, and one reason opened in full. */
  async clean() {
    const p = await open("/cleaner", {width: 680, height: 640, scale: 2.5, css: `${page(640)} main > div > div:has(> input[type=search]), main div:has(> input[type=search]) { display: none !important }`, storage: SOLID});
    await p.run(`__held.add("start_scan")`);
    const f = await film(p, "clean", {x: 0, y: 0, w: 640, h: 640}, {transparent: true});
    await f.place(560, 600);
    await p.run(`[...document.querySelectorAll("main button")].find((b) => b.textContent.trim().startsWith("Scan")).click()`);
    await p.sleep(120);
    const spots = ["Google\\\\Chrome\\\\User Data", "Microsoft\\\\Edge\\\\User Data", "npm-cache\\\\_cacache", "Temp", "Packages", "CrashDumps"];
    f.mark("scan");
    await f.hold(48, (i) => p.run(`__emit("scan:progress", {scanId: "s1", module: "cleaner", itemsScanned: ${Math.round(18240 * ((i + 1) / 48) ** 1.6)}, itemsTotal: 18240, currentPath: "C:\\\\Users\\\\Demo\\\\AppData\\\\Local\\\\${spots[Math.floor(i / 8) % spots.length]}", pct: null})`));
    await p.run(`__release("start_scan")`);
    await p.sleep(200);
    f.mark("results");
    await f.hold(24);
    const row = await p.box("main li button", "Chrome");
    await f.move(row, 34, [0.42, 0.7]);
    await f.hold(6);
    f.mark("reason");
    await f.click(70);
    await f.move(await p.box("main button", "Clean up"), 34);
    await f.hold(4);
    f.mark("clean");
    await f.click(4);
    f.save();
    await p.close();
  },

  /** The question before anything moves. */
  async dialog() {
    const p = await open("/cleaner", {width: 680, height: 640, scale: 3, css: page(640), storage: SOLID});
    await p.run(`[...document.querySelectorAll("main button")].find((b) => b.textContent.trim().startsWith("Scan")).click()`);
    await p.sleep(300);
    await p.run(`[...document.querySelectorAll("main button")].find((b) => b.textContent.trim() === "Clean up").click()`);
    await p.sleep(200);
    const dialog = even(await p.box("[role=alertdialog]"));
    const f = await film(p, "dialog", dialog);
    await f.place(dialog.x + dialog.w * 0.5, dialog.y + dialog.h * 0.5);
    await f.hold(16);
    await f.move(await p.box("[role=alertdialog] button", "Clean up"), 30);
    await f.hold(6);
    f.mark("click");
    await f.down();
    await f.hold(6);
    f.save();
    await p.close();
  },

  /** Quarantine: the batch waits, one click brings it back. */
  async drawer() {
    const p = await open("/cleaner", {width: 680, height: 420, scale: 3, css: page(640), storage: SOLID, state: {batches: [{batchId: "b1", itemCount: 6, sizeBytes: Math.round(9.485 * GB), quarantinedAt: new Date().toISOString(), purgeAfter: new Date(Date.now() + 7 * 864e5 - 6e4).toISOString()}]}});
    await p.run(`[...document.querySelectorAll("button")].find((b) => b.textContent.includes("Quarantine")).click()`);
    await p.sleep(300);
    const drawer = even(await p.box("aside[aria-label=Quarantine]"));
    const f = await film(p, "drawer", {...drawer, h: 330});
    await f.place(drawer.x + 150, 330);
    await f.hold(30);
    await f.move(await p.box("aside[aria-label=Quarantine] li button", "Restore"), 34);
    await f.hold(4);
    await p.run(`__held.add("quarantine_restore")`);
    f.mark("click");
    await f.click(2);
    await f.hold(26, (i) => p.run(`__emit("quarantine:restore-progress", {batchId: "b1", itemsDone: ${Math.min(6, Math.floor(i / 4))}, itemsTotal: 6, currentPath: "C:\\\\Users\\\\Demo\\\\AppData\\\\Local\\\\npm-cache\\\\_cacache"})`));
    await p.run(`__release("quarantine_restore")`);
    await p.sleep(200);
    f.mark("restored");
    await f.hold(60);
    f.save();
    await p.close();
  },

  /** Two levels of the disk map, and where each block of the first one sits. */
  async map() {
    const p = await open("/treemap", {width: 1180, height: 760, scale: 2.5, css: `${page(1000)} main > div { height: 700px !important } main > div > div.grid { grid-template-columns: 1fr !important } main > div > div.grid > aside { display: none !important }`, storage: SOLID});
    const box = even(await p.box("main canvas"));
    await p.run(`document.activeElement?.blur()`);
    await p.still(join(PUBLIC, "map.png"), {clip: box, transparent: true});
    const sizes = [412, 318, 186, 121, 98, 54, 36, 17, 9].map((sizeBytes) => ({sizeBytes}));
    const blocks = squarify(sizes, (s) => s.sizeBytes, {x: 0, y: 0, w: box.w, h: box.h}).map(({x, y, w, h}) => [x, y, w, h].map((n) => +n.toFixed(1)));
    const first = blocks[0];
    await p.run(`(() => { const c = document.querySelector("main canvas"); const r = c.getBoundingClientRect(); c.dispatchEvent(new MouseEvent("click", {bubbles: true, clientX: r.x + ${first[0] + 40}, clientY: r.y + ${first[1] + 80}})); })()`);
    await p.sleep(400);
    await p.still(join(PUBLIC, "map-inside.png"), {clip: box, transparent: true});
    const bar = even(await p.box("main section", "Map it again"));
    await p.still(join(PUBLIC, "map-inside-bar.png"), {clip: bar, transparent: true});
    await p.run(`[...document.querySelectorAll("nav button")].find((b) => b.textContent.trim() === "D:\\\\").click()`);
    await p.sleep(300);
    await p.still(join(PUBLIC, "map-bar.png"), {clip: bar, transparent: true});
    writeFileSync(join(DEMO, "src/clips/map.json"), JSON.stringify({width: box.w, height: box.h, bar: [bar.w, bar.h], blocks}));
    console.log("map:", box, bar);
    await p.close();
  },

  /** One slider for every monitor. */
  async brightness() {
    const p = await open("/monitor-brightness", {width: 800, height: 640, scale: 2.5, css: page(640), storage: {...SOLID, "winknife.brightness.syncMode": "equal"}});
    const card = even(await p.box("#monitor-brightness"));
    const slider = await p.box("#brightness-all");
    const f = await film(p, "brightness", {...card, h: Math.round(slider.y + slider.h + 44 - card.y)}, {probe: `+document.querySelector("#brightness-all").value`});
    const at = (percent) => ({x: slider.x + 8 + (slider.w - 16) * (percent / 100), y: slider.y + slider.h / 2});
    await f.place(at(94).x, at(0).y + 60);
    await f.hold(10);
    await f.move(at(82), 22);
    f.mark("drag");
    await f.down();
    await f.move(at(16), 44);
    await f.hold(6);
    await f.move(at(70), 38);
    await f.up();
    await f.hold(24);
    f.save();
    await p.close();
  },

  /** The Windows + P choices. */
  async displays() {
    const p = await open("/displays", {width: 800, height: 640, scale: 2.5, css: page(640), storage: SOLID});
    const card = even(await p.box("#displays"));
    const modes = await p.box("#displays [role=group]");
    const f = await film(p, "displays", {...card, h: Math.round(modes.y + modes.h + 18 - card.y)});
    await f.place(card.x + card.w * 0.3, modes.y + modes.h + 10);
    await f.hold(12);
    await f.move(await p.box("#displays button", "Extend"), 28);
    await f.hold(4);
    f.mark("extend");
    await f.click(34);
    await f.move(await p.box("#displays button", "Second screen only"), 24);
    await f.hold(3);
    f.mark("second");
    await f.click(40);
    f.save();
    await p.close();
  },

  /** Taskbar style, then the live wallpaper switch. */
  async desktop() {
    const picture = [...readFileSync(join(PUBLIC, "sky-thumb.png"))];
    const p = await open("/desktop", {width: 800, height: 700, scale: 2.5, css: page(640), storage: SOLID, state: {picture}});
    const top = await p.box("section", "Live wallpaper");
    const bar = await p.box("#taskbar-style");
    const f = await film(p, "desktop", even({x: top.x, y: top.y, w: top.w, h: bar.y + bar.h - top.y}), {transparent: true});
    await f.place(bar.x + bar.w * 0.7, bar.y + bar.h - 6);
    await f.hold(12);
    await f.move(await p.box("#taskbar-style label", "Clear"), 28);
    await f.hold(4);
    f.mark("clear");
    await f.click(26);
    await f.move(await p.box("section input[type=checkbox]"), 34);
    await f.hold(4);
    f.mark("play");
    await f.click(60);
    f.save();
    await p.close();
  },

  /** A note: heading, highlight, a tick and a sum. */
  async note() {
    const size = [340, 330];
    const style = {font: "", fontSize: 18, lineSpacing: 150, opacity: 100, color: null, ink: null};
    const p = await open("/note", {width: size[0], height: size[1], scale: 4, label: "note-x", state: {note: {id: "x", text: "Studio move\n☑ Sign the lease\n☐ Book the van\n", marks: [], paper: "straw", layer: "normal", folded: false, remindAt: null, due: false, app: null, image: null, size, style}}});
    const line = (n) => p.box(`.cm-line:nth-child(${n})`);
    const f = await film(p, "note", {x: 0, y: 0, w: size[0], h: size[1]});
    const title = await line(1);
    await f.place(210, 250);
    await f.hold(14);
    await f.move({x: title.x + 118, y: title.y + title.h / 2}, 26);
    await f.down();
    await f.move({x: title.x + 1, y: title.y + title.h / 2}, 22);
    await f.up();
    f.mark("select");
    await f.hold(10);
    await f.move(await p.box("[role=toolbar] [aria-label=Heading]"), 18);
    f.mark("heading");
    await f.click(8);
    await f.move(await p.box("[role=toolbar] [aria-label=Highlight]"), 14);
    await f.click(6);
    await f.move(await p.box("[role=toolbar] button[aria-label=Green]"), 14);
    f.mark("highlight");
    await f.click(8);
    const last = await line(4);
    const van = await line(3);
    await f.move({x: van.x + 10, y: van.y + van.h / 2}, 24);
    f.mark("tick");
    await f.click(12);
    await f.move({x: last.x + 60, y: last.y + last.h / 2}, 18);
    await f.click(4);
    f.mark("type");
    await f.type("Rent 1250*12 =", 4);
    f.mark("sum");
    await f.hold(70);
    f.save();
    await p.close();
  },

  /** Two quiet notes for the back of the shot. */
  async papers() {
    const size = [300, 250];
    const style = {font: "", fontSize: 17, lineSpacing: 150, opacity: 100, color: null, ink: null};
    const notes = {
      "note-paint": {paper: "sage", text: "Paint\nWalls 4*38 =\nPrimer 2*24 =\nBrushes 19 + 11 =", marks: [{kind: "heading", value: "on", from: 0, to: 5}]},
      "note-calls": {paper: "shell", text: "Calls\n☑ Landlord\n☑ Internet\n☐ Movers", marks: [{kind: "heading", value: "on", from: 0, to: 5}]},
    };
    for (const [name, note] of Object.entries(notes)) {
      const p = await open("/note", {width: size[0], height: size[1], scale: 3, label: "note-x", css: ".cm-cursorLayer { display: none } .cm-content { caret-color: transparent !important }", state: {note: {id: "x", layer: "normal", folded: false, remindAt: null, due: false, app: null, image: null, size, style, ...note}}});
      await p.still(join(PUBLIC, `${name}.png`));
      await p.close();
    }
  },
};

const wanted = process.argv.slice(2);
const names = wanted.length ? wanted : Object.keys(takes);
const failed = [];
await Promise.all(names.map((name) => takes[name]().catch((error) => failed.push([name, error]))));
for (const [name, error] of failed) console.error(`${name} failed:`, error);
process.exit(failed.length ? 1 : 0);
