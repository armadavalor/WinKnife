// Updates an installed, running older WinKnife through its own updater and
// checks that the new version comes back with the old settings.
//
// The app must run with --remote-debugging-port=9222 (install-smoke.yml).
// Throwaway machine only: this replaces the installed app.
//
// Usage: node scripts/qa/update-smoke.mjs <from-version> <to-version>

const [from, to] = process.argv.slice(2);
if (!from || !to) {
  console.error("usage: node scripts/qa/update-smoke.mjs <from-version> <to-version>");
  process.exit(2);
}

const POLL_MS = 1000;
const START_TIMEOUT_MS = 120_000;
const UPDATE_TIMEOUT_MS = 300_000;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Run an app command in the page; null when the app is not reachable. */
async function invoke(command, args = {}) {
  let ws;
  try {
    const list = await (await fetch("http://127.0.0.1:9222/json/list")).json();
    const page = list.find((t) => t.type === "page" && /^https?:/.test(t.url));
    if (!page) return null;
    ws = new WebSocket(page.webSocketDebuggerUrl);
    await new Promise((ok, fail) => {
      ws.onopen = ok;
      ws.onerror = fail;
    });
    const expression = `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)})
      .then((value) => ({ value }), (error) => ({ error: JSON.stringify(error) }))`;
    const reply = await new Promise((ok, fail) => {
      ws.onmessage = (event) => ok(JSON.parse(event.data));
      ws.onclose = () => fail(new Error("closed"));
      ws.send(
        JSON.stringify({
          id: 1,
          method: "Runtime.evaluate",
          params: { expression, awaitPromise: true, returnByValue: true },
        }),
      );
    });
    return reply.result?.result?.value ?? null;
  } catch {
    return null;
  } finally {
    ws?.close();
  }
}

/** Wait until the app answers as `version`; returns its update settings. */
async function waitFor(version, timeout) {
  const deadline = Date.now() + timeout;
  let last = "no answer";
  while (Date.now() < deadline) {
    const reply = await invoke("plugin:app|version");
    if (reply?.value === version) return (await invoke("update_check_state"))?.value;
    if (reply) last = JSON.stringify(reply);
    await sleep(POLL_MS);
  }
  throw new Error(`WinKnife ${version} did not answer in time (last: ${last})`);
}

await waitFor(from, START_TIMEOUT_MS);
const saved = await invoke("update_check_set_enabled", { enabled: true });
if (!saved?.value?.enabled) throw new Error(`could not save a setting: ${JSON.stringify(saved)}`);
console.log(`${from} is running, starting its updater`);

// The installer closes the app, so a missing reply is the normal outcome.
const result = await invoke("update_install");
if (result?.error) throw new Error(`update_install failed: ${result.error}`);

const state = await waitFor(to, UPDATE_TIMEOUT_MS);
if (!state?.enabled) throw new Error(`settings were lost in the update: ${JSON.stringify(state)}`);
console.log(`${to} is running and kept the settings`);
