// Records the real WinKnife UI without WinKnife: the static build in headless
// Chrome, with a fake backend (mock.js). Nothing on this PC is read or changed.
// Time is stepped by hand, so a slow screenshot never drops or stretches a frame.
import {spawn, spawnSync} from "node:child_process";
import {existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from "node:fs";
import {createServer} from "node:http";
import {tmpdir} from "node:os";
import {dirname, extname, join} from "node:path";
import {fileURLToPath} from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
export const DEMO = join(here, "..");
const BUILD = process.env.WINKNIFE_BUILD ?? join(DEMO, "../build");
const CHROME = process.env.CHROME ?? "C:/Program Files/Google/Chrome/Application/chrome.exe";
const FFMPEG = join(DEMO, "node_modules/@remotion/compositor-win32-x64-msvc/ffmpeg.exe");
export const FPS = 60;
const TYPES = {".js": "text/javascript", ".css": "text/css", ".html": "text/html", ".svg": "image/svg+xml", ".png": "image/png", ".woff2": "font/woff2"};

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
/** Ease in and out; the same curve the camera uses in the film. */
const ease = (t) => (t < 0.5 ? 4 * t * t * t : 1 - (-2 * t + 2) ** 3 / 2);

function serve() {
  const server = createServer((request, response) => {
    let file = join(BUILD, decodeURIComponent(request.url.split("?")[0]));
    if (!extname(file) || !existsSync(file)) file = join(BUILD, "index.html");
    response.setHeader("content-type", TYPES[extname(file)] ?? "application/octet-stream");
    response.end(readFileSync(file));
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}

/** Open `route` of the app at `width` x `height` CSS pixels, drawn at `scale`. */
export async function open(route, {width, height, scale = 2, state = {}, storage = {}, label = "main", css = ""}) {
  const server = await serve();
  const profile = mkdtempSync(join(tmpdir(), "winknife-demo-"));
  const chrome = spawn(CHROME, ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--hide-scrollbars", "--force-color-profile=srgb", "about:blank"], {stdio: "ignore"});
  let target;
  for (let i = 0; i < 60 && !target; i++) {
    await sleep(250);
    try {
      const port = readFileSync(join(profile, "DevToolsActivePort"), "utf8").split("\n")[0];
      target = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === "page");
    } catch {}
  }
  if (!target) throw new Error("Chrome did not start");
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve) => (socket.onopen = resolve));
  let id = 0;
  const pending = new Map();
  socket.onmessage = (event) => {
    const message = JSON.parse(event.data);
    if (message.id) {
      pending.get(message.id)?.(message);
      pending.delete(message.id);
    } else if (message.method === "Runtime.exceptionThrown") {
      console.error("page error:", message.params.exceptionDetails.exception?.description);
    }
  };
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      pending.set(++id, (m) => (m.error ? reject(new Error(`${method}: ${m.error.message}`)) : resolve(m.result)));
      socket.send(JSON.stringify({id, method, params}));
    });
  const run = async (expression) => {
    const {result, exceptionDetails} = await send("Runtime.evaluate", {expression, returnByValue: true, awaitPromise: true});
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
    return result.value;
  };

  await send("Page.enable");
  await send("Runtime.enable");
  await send("Emulation.setFocusEmulationEnabled", {enabled: true});
  await send("Emulation.setDeviceMetricsOverride", {width, height, deviceScaleFactor: scale, mobile: false});
  const seed = {"winknife.locale": "en", ...storage};
  await send("Page.addScriptToEvaluateOnNewDocument", {
    source: `for (const [k, v] of Object.entries(${JSON.stringify(seed)})) localStorage.setItem(k, v);
window.__label = ${JSON.stringify(label)}; window.__given = ${JSON.stringify(state)};
${readFileSync(join(here, "mock.js"), "utf8")}
addEventListener("DOMContentLoaded", () => { const s = document.createElement("style"); s.textContent = ${JSON.stringify(css)}; document.head.append(s); });`,
  });
  await send("Page.navigate", {url: `http://127.0.0.1:${server.address().port}${route}`});
  for (let i = 0; i < 60 && !(await run(`!!document.querySelector("main button, main canvas, .cm-line")`).catch(() => false)); i++) await sleep(250);
  await sleep(800);
  const path = route.split(/[?#]/)[0];
  if ((await run("location.pathname")) !== path) throw new Error(`wrong page for ${route}`);

  /** Box of the first element matching `selector` (and containing `text`), in CSS pixels. */
  const box = async (selector, text) => {
    const found = await run(`(() => {
      const e = [...document.querySelectorAll(${JSON.stringify(selector)})].find((n) => ${JSON.stringify(text ?? "")} === "" || n.textContent.includes(${JSON.stringify(text ?? "")}));
      if (!e) return null; const r = e.getBoundingClientRect(); return {x: r.x, y: r.y, w: r.width, h: r.height}; })()`);
    if (!found) throw new Error(`nothing matches ${selector} ${text ?? ""}`);
    return found;
  };

  const still = async (file, {clip, transparent = false} = {}) => {
    await send("Emulation.setDefaultBackgroundColorOverride", transparent ? {color: {r: 0, g: 0, b: 0, a: 0}} : {});
    const {data} = await send("Page.captureScreenshot", {format: "png", ...(clip ? {clip: {x: clip.x, y: clip.y, width: clip.w, height: clip.h, scale: 1}} : {})});
    mkdirSync(dirname(file), {recursive: true});
    writeFileSync(file, Buffer.from(data, "base64"));
  };

  const close = async () => {
    await send("Browser.close").catch(() => {});
    socket.close();
    server.close();
    await sleep(400);
    try {
      rmSync(profile, {recursive: true, force: true});
    } catch {}
  };

  return {send, run, box, still, close, sleep, width, height, scale};
}

/**
 * Film `clip` (a CSS box) of an open page. Every call that takes `frames`
 * writes that many frames; the pointer path is kept apart from the picture, so
 * the film can draw a crisp cursor at any zoom. `probe` is a page expression
 * whose value is kept for every frame (the film dims with the real slider).
 */
export async function film(page, name, clip, {transparent = false, probe} = {}) {
  const dir = mkdtempSync(join(tmpdir(), "winknife-frames-"));
  const track = [];
  const marks = {};
  let count = 0;
  let pointer = {x: clip.x + clip.w * 0.8, y: clip.y + clip.h * 0.9, down: 0};

  await page.run(`window.__start = new WeakMap(); window.__clock = 0;
    window.__step = (ms) => { __clock += ms; for (const a of document.getAnimations()) {
      if (!__start.has(a)) { __start.set(a, __clock); a.pause(); }
      const t = __clock - __start.get(a); const end = a.effect.getComputedTiming().endTime;
      if (Number.isFinite(end) && t >= end) { try { a.finish(); } catch {} } else a.currentTime = t; }
      return new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))); }; __step(0)`);

  await page.send("Emulation.setDefaultBackgroundColorOverride", transparent ? {color: {r: 0, g: 0, b: 0, a: 0}} : {});
  const mouse = (type, extra = {}) =>
    page.send("Input.dispatchMouseEvent", {type, x: pointer.x, y: pointer.y, button: type === "mouseMoved" && !pointer.down ? "none" : "left", buttons: pointer.down, clickCount: type === "mouseMoved" ? 0 : 1, ...extra});
  const shoot = async () => {
    await page.run(`__step(${1000 / FPS})`);
    const {data} = await page.send("Page.captureScreenshot", {format: "png", optimizeForSpeed: true, clip: {x: clip.x, y: clip.y, width: clip.w, height: clip.h, scale: 1}});
    writeFileSync(join(dir, `${String(count).padStart(5, "0")}.png`), Buffer.from(data, "base64"));
    track.push([+(pointer.x - clip.x).toFixed(1), +(pointer.y - clip.y).toFixed(1), pointer.down, ...(probe ? [await page.run(probe)] : [])]);
    count += 1;
  };

  const f = {
    hold: async (frames, each) => {
      for (let i = 0; i < frames; i++) {
        await each?.(i, frames);
        await shoot();
      }
    },
    /** Glide the pointer to a point or to the middle of a box; `at` picks another spot in the box. */
    move: async (to, frames, at = [0.5, 0.5]) => {
      const from = {...pointer};
      const x = to.x + (to.w ?? 0) * at[0];
      const y = to.y + (to.h ?? 0) * at[1];
      for (let i = 1; i <= frames; i++) {
        const t = ease(i / frames);
        // A hand moves in a shallow arc, not along a ruler.
        const bow = pointer.down ? 0 : Math.sin(Math.PI * t) * Math.min(14, Math.hypot(x - from.x, y - from.y) * 0.05);
        pointer.x = from.x + (x - from.x) * t;
        pointer.y = from.y + (y - from.y) * t - bow;
        await mouse("mouseMoved");
        await shoot();
      }
    },
    /** Put the pointer somewhere without filming the way there. */
    place: async (x, y) => {
      pointer = {x, y, down: 0};
      await mouse("mouseMoved");
    },
    down: async () => {
      pointer.down = 1;
      await mouse("mousePressed");
    },
    up: async () => {
      pointer.down = 0;
      await mouse("mouseReleased");
    },
    click: async (after = 8) => {
      await f.down();
      await f.hold(5);
      await f.up();
      await f.hold(after);
    },
    type: async (text, frames = 3) => {
      for (const c of text) {
        if (c === "\n") {
          const key = {key: "Enter", code: "Enter", windowsVirtualKeyCode: 13};
          await page.send("Input.dispatchKeyEvent", {type: "keyDown", text: "\r", ...key});
          await page.send("Input.dispatchKeyEvent", {type: "keyUp", ...key});
        } else {
          await page.send("Input.dispatchKeyEvent", {type: "char", text: c, key: c});
        }
        await f.hold(frames);
      }
    },
    /** Remember the current frame, so the film can cut or caption on it. */
    mark: (label) => (marks[label] = count),
    save: () => {
      const file = join(DEMO, "public/clips", `${name}.${transparent ? "webm" : "mp4"}`);
      mkdirSync(dirname(file), {recursive: true});
      mkdirSync(join(DEMO, "src/clips"), {recursive: true});
      const codec = transparent
        ? ["-c:v", "libvpx-vp9", "-crf", "16", "-b:v", "0", "-pix_fmt", "yuva420p", "-row-mt", "1", "-cpu-used", "2", "-auto-alt-ref", "0"]
        : ["-c:v", "libx264", "-preset", "slow", "-crf", "14", "-pix_fmt", "yuv420p", "-movflags", "+faststart"];
      const made = spawnSync(FFMPEG, ["-y", "-loglevel", "error", "-framerate", String(FPS), "-i", join(dir, "%05d.png"), "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2:out_color_matrix=bt709:out_range=tv", ...codec, "-g", "30", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", file], {encoding: "utf8"});
      if (made.status !== 0) throw new Error(made.stderr);
      writeFileSync(join(DEMO, "src/clips", `${name}.json`), JSON.stringify({file: `clips/${name}.${transparent ? "webm" : "mp4"}`, width: clip.w, height: clip.h, frames: count, marks, track}));
      rmSync(dir, {recursive: true, force: true});
      console.log(`${name}: ${count} frames, ${clip.w}x${clip.h}`, marks);
    },
  };
  return f;
}
