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
      !location.pathname.startsWith("/packs/")) return;
  const configured = Number(new URLSearchParams(location.search).get("fps"));
  const interval = 1000 / ([15, 20, 30].includes(configured) ? configured : 30);
  const request = window.requestAnimationFrame.bind(window);
  const cancel = window.cancelAnimationFrame.bind(window);
  const callbacks = new Map();
  // Monitor frames of one wallpaper share a clock, so they draw in the same
  // vsync and the desktop is composed once per frame instead of once per monitor.
  const clock = top.__winknifeClock ??= { last: 0, next: 0 };
  const absolute = now => performance.timeOrigin + now;
  let nextId = 0;
  let pending = null;
  let timer = null;
  let paused = false;

  // Sleep between frames: a pending animation frame makes Chromium run its
  // whole pipeline on every vsync (144 times a second for 30 drawn frames).
  // The lead leaves room for one vsync; long waits get the coarse system timer.
  function schedule() {
    if (paused || pending !== null || timer !== null || !callbacks.size) return;
    const wait = clock.next - absolute(performance.now());
    const sleep = wait - (wait > 32 ? 18 : 8);
    if (sleep < 1) {
      pending = request(pump);
      return;
    }
    timer = setTimeout(() => {
      timer = null;
      pending = request(pump);
    }, sleep);
  }

  function pump(now) {
    pending = null;
    if (paused) return;
    const time = absolute(now);
    const sibling = Math.abs(time - clock.last) < 1;
    // An even spacing, never shorter than the interval: catching up would
    // alternate long and short frames, which packages with their own limiter drop.
    if (sibling || time + 0.5 >= clock.next || clock.next - time > 1000) {
      if (!sibling) {
        clock.last = time;
        clock.next = time + interval;
      }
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
    clearTimeout(timer);
    pending = timer = null;
  });
  window.addEventListener("winknife:resume", () => {
    paused = false;
    schedule();
  });
})();
