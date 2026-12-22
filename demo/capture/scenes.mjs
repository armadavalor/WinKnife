// The takes of the README film. `node capture/scenes.mjs` films all of them,
// `node capture/scenes.mjs note map` only those. See README.md.
import {writeFileSync} from "node:fs";
import {join} from "node:path";
import {squarify} from "../../src/lib/treemap/squarify.ts";
import {DEMO, film, open} from "./lib.mjs";

const PUBLIC = join(DEMO, "public/clips");
const GB = 1024 ** 3;
/** The app's own sky stays off: the film puts the cards on its sky. */
const NO_SKY = "canvas.fixed, .bg-grain { display: none !important } html, body { background: transparent !important }";
/** Only the page, `width` pixels wide, without the title bar and the sidebar. */
const page = (width) => `${NO_SKY} main { position: fixed !important; inset: 0 auto auto 0; width: ${width}px; height: 100vh; overflow: hidden !important } main > div { padding: 0 !important; margin: 0 !important; max-width: none !important }
  div:has(> main) > :not(main), header[data-tauri-drag-region] { display: none !important }`;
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
    const p = await open("/cleaner", {width: 600, height: 360, scale: 3, css: `${page(560)} main div:has(> input[type=search]) { display: none !important }
      .sticky { margin: 0 !important; padding: 12px 16px !important; border: 1px solid var(--color-surface-3); border-radius: 12px; background: var(--color-surface-0) !important }`, storage: SOLID});
    await p.run(`__held.add("start_scan")`);
    const f = await film(p, "clean", {x: 0, y: 0, w: 560, h: 360}, {transparent: true});
    await f.place(430, 290);
    await p.run(`[...document.querySelectorAll("main button")].find((b) => b.textContent.trim().startsWith("Scan")).click()`);
    await p.sleep(120);
    const spots = ["Google\\\\Chrome\\\\User Data", "Microsoft\\\\Edge\\\\User Data", "npm-cache\\\\_cacache", "Temp", "Packages", "CrashDumps"];
    f.mark("scan");
    await f.hold(26, (i) => p.run(`__emit("scan:progress", {scanId: "s1", module: "cleaner", itemsScanned: ${Math.round(18240 * ((i + 1) / 26) ** 1.6)}, itemsTotal: 18240, currentPath: "C:\\\\Users\\\\Demo\\\\AppData\\\\Local\\\\${spots[Math.floor(i / 8) % spots.length]}", pct: null})`));
    await p.run(`__release("start_scan")`);
    await p.sleep(200);
    f.mark("results");
    await f.hold(16);
    const row = await p.box("main li button", "Chrome");
    await f.move(row, 28, [0.42, 0.7]);
    await f.hold(3);
    f.mark("reason");
    await f.click(8);
    await f.move({x: row.x + row.w + 14, y: row.y + row.h + 44}, 18); // off the text it opened
    await f.hold(30);
    await f.move(await p.box("main button", "Clean up"), 28);
    await f.hold(3);
    f.mark("click");
    await f.down();
    await f.hold(6);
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
    await f.place(dialog.x + dialog.w * 0.35, dialog.y + dialog.h * 0.9);
    await f.hold(24);
    await f.move(await p.box("[role=alertdialog] button", "Clean up"), 24);
    await f.hold(4);
    f.mark("click");
    await f.down();
    await f.hold(6);
    f.save();
    await p.close();
  },

  /** Quarantine: the batch waits, one click brings it back. */
  async drawer() {
    const p = await open("/cleaner", {width: 680, height: 460, scale: 3, css: page(640), storage: SOLID, state: {batches: [{batchId: "b1", itemCount: 6, sizeBytes: Math.round(9.485 * GB), quarantinedAt: new Date().toISOString(), purgeAfter: new Date(Date.now() + 7 * 864e5 - 6e4).toISOString()}]}});
    await p.run(`[...document.querySelectorAll("button")].find((b) => b.textContent.includes("Quarantine")).click()`);
    await p.sleep(300);
    const drawer = even(await p.box("aside[aria-label=Quarantine]"));
    const f = await film(p, "drawer", {...drawer, h: 372});
    await f.place(drawer.x + 150, 330);
    await f.hold(20);
    await f.move(await p.box("aside[aria-label=Quarantine] li button", "Restore"), 26);
    await f.hold(4);
    await p.run(`__held.add("quarantine_restore")`);
    f.mark("click");
    await f.click(2);
    await f.hold(22, (i) => p.run(`__emit("quarantine:restore-progress", {batchId: "b1", itemsDone: ${Math.min(6, Math.floor(i / 3))}, itemsTotal: 6, currentPath: "C:\\\\Users\\\\Demo\\\\AppData\\\\Local\\\\npm-cache\\\\_cacache"})`));
    await p.run(`__release("quarantine_restore")`);
    await p.sleep(200);
    f.mark("restored");
    await f.hold(60);
    f.save();
    await p.close();
  },

  /** Two levels of the disk map, and where each block of the first one sits. */
  async map() {
    const p = await open("/treemap", {width: 900, height: 700, scale: 3, css: `${page(720)} main > div { height: 560px !important } main .min-h-96 { min-height: 0 !important } main .min-h-96 ~ * { visibility: hidden !important } main > div > div.grid { grid-template-columns: 1fr !important } main > div > div.grid > aside { display: none !important }`, storage: SOLID});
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
    await f.hold(6);
    await f.move(at(82), 16);
    f.mark("drag");
    await f.down();
    await f.move(at(20), 32);
    await f.hold(3);
    await f.move(at(82), 28);
    await f.up();
    await f.hold(20);
    f.save();
    await p.close();
  },

  /** The Windows + P choices. */
  async displays() {
    const p = await open("/displays", {width: 1040, height: 640, scale: 2.5, css: page(640), storage: SOLID});
    const card = even(await p.box("#displays"));
    const modes = await p.box("#displays [role=group]");
    const f = await film(p, "displays", {...card, h: Math.round(modes.y + modes.h + 18 - card.y)});
    await f.place(card.x + card.w * 0.3, modes.y + modes.h + 10);
    await f.hold(8);
    await f.move(await p.box("#displays button", "Extend"), 22);
    await f.hold(3);
    f.mark("click");
    await f.click(56);
    f.save();
    await p.close();
  },

  /** The taskbar styles; the film's own taskbar follows the click. */
  async taskbar() {
    const p = await open("/taskbar-style", {width: 800, height: 400, scale: 2.5, css: `${page(640)} main > div > div:last-child { display: none !important }`, storage: SOLID});
    const card = even(await p.box("#taskbar-style"));
    const f = await film(p, "taskbar", {...card, h: card.h + 46}, {transparent: true});
    await f.place(card.x + card.w * 0.55, card.y + card.h - 8);
    await f.hold(8);
    await f.move(await p.box("#taskbar-style label", "Clear"), 22);
    await f.hold(3);
    f.mark("click");
    await f.click(56);
    f.save();
    await p.close();
  },

  /** A note: heading, highlight, a tick and a sum. */
  async note() {
    const size = [330, 262];
    const style = {font: "", fontSize: 18, lineSpacing: 150, opacity: 100, color: null, ink: null};
    const p = await open("/note", {width: size[0], height: size[1], scale: 4, label: "note-x", state: {note: {id: "x", text: "Studio move\n☑ Sign the lease\n☐ Book the van\n", marks: [], paper: "straw", layer: "normal", folded: false, remindAt: null, due: false, app: null, image: null, size, style}}});
    const line = (n) => p.box(`.cm-line:nth-child(${n})`);
    const f = await film(p, "note", {x: 0, y: 0, w: size[0], h: size[1]});
    const title = await line(1);
    await f.place(200, 200);
    await f.hold(10);
    await f.move({x: title.x + 118, y: title.y + title.h / 2}, 18);
    await f.down();
    await f.move({x: title.x + 1, y: title.y + title.h / 2}, 16);
    await f.up();
    f.mark("select");
    await f.hold(5);
    await f.move(await p.box("[role=toolbar] [aria-label=Heading]"), 14);
    f.mark("heading");
    await f.click(8);
    await f.move(await p.box("[role=toolbar] [aria-label=Highlight]"), 12);
    await f.click(4);
    await f.move(await p.box("[role=toolbar] button[aria-label=Green]"), 12);
    f.mark("highlight");
    await f.click(8);
    const last = await line(4);
    await f.move({x: last.x + 90, y: last.y + last.h / 2}, 18);
    await f.click(3);
    await f.move({x: 262, y: 214}, 14);
    f.mark("type");
    await f.type("Rent 1250*12 =", 3);
    f.mark("sum");
    await f.hold(18);
    await f.move(await p.box(".cm-line:nth-child(3) .box"), 20, [0.4, 0.5]);
    f.mark("tick");
    await f.click(8);
    await f.move({x: 150, y: 214}, 18);
    await f.hold(24);
    await p.sleep(800); // the note saves itself after a pause
    if (!(await p.run("__state.note.text")).includes("☑ Book the van")) throw new Error("the box was not ticked");
    f.save();
    await p.close();
  },

  /** A quiet second note beside the first. */
  async paint() {
    const size = [300, 250];
    const style = {font: "", fontSize: 17, lineSpacing: 150, opacity: 100, color: null, ink: null};
    const note = {id: "x", paper: "sage", text: "Paint\nWalls 4*38 =\nPrimer 2*24 =\nBrushes 19 + 11 =", marks: [{kind: "heading", value: "on", from: 0, to: 5}], layer: "normal", folded: false, remindAt: null, due: false, app: null, image: null, size, style};
    const p = await open("/note", {width: size[0], height: size[1], scale: 3, label: "note-x", css: ".cm-cursorLayer { display: none } .cm-content { caret-color: transparent !important }", state: {note}});
    await p.still(join(PUBLIC, "note-paint.png"));
    await p.close();
  },
};

const wanted = process.argv.slice(2);
const names = wanted.length ? wanted : Object.keys(takes);
const failed = [];
await Promise.all(names.map((name) => takes[name]().catch((error) => failed.push([name, error]))));
for (const [name, error] of failed) console.error(`${name} failed:`, error);
process.exit(failed.length ? 1 : 0);
