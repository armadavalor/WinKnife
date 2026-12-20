// Wallpapers share WinKnife's WebView2 process, so peer connections are removed
// here; requests are already limited by CSP and the resource filter.
(() => {
  if (location.origin !== "https://winknife-wp.localhost") return;
  for (const name of ["RTCPeerConnection", "webkitRTCPeerConnection", "RTCDataChannel"]) {
    try { Object.defineProperty(window, name, { value: undefined, configurable: false }); } catch {}
  }
})();
// Let packages use their usual animation API while respecting the configured FPS.
(() => {
  if (location.origin !== "https://winknife-wp.localhost" ||
      !location.pathname.startsWith("/packs/") ||
      location.pathname.startsWith("/packs/pilot/")) return;
  const configured = Number(new URLSearchParams(location.search).get("fps"));
  const interval = 1000 / ([15, 20, 30].includes(configured) ? configured : 30);
  const request = window.requestAnimationFrame.bind(window);
  const cancel = window.cancelAnimationFrame.bind(window);
  const callbacks = new Map();
  let nextId = 0;
  let pending = null;
  let paused = false;
  let nextFrame = performance.now();

  function schedule() {
    if (!paused && pending === null && callbacks.size) pending = request(pump);
  }

  function pump(now) {
    pending = null;
    if (paused) return;
    if (now + 0.5 >= nextFrame) {
      nextFrame = now >= nextFrame + interval ? now + interval : nextFrame + interval;
      const ready = [...callbacks.keys()];
      for (const id of ready) {
        const callback = callbacks.get(id);
        callbacks.delete(id);
        if (callback) {
          try { callback(now); } catch (error) { reportError(error); }
        }
      }
    }
    schedule();
  }

  window.requestAnimationFrame = callback => {
    if (typeof callback !== "function") throw new TypeError("Expected an animation callback");
    const id = ++nextId;
    callbacks.set(id, callback);
    schedule();
    return id;
  };
  window.cancelAnimationFrame = id => callbacks.delete(id);
  window.addEventListener("winknife:pause", () => {
    paused = true;
    if (pending !== null) cancel(pending);
    pending = null;
  });
  window.addEventListener("winknife:resume", () => {
    paused = false;
    nextFrame = performance.now();
    schedule();
  });
})();
