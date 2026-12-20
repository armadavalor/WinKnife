/** Apply one delta to the fixed start values of a relative gesture. */
export function relativeBrightness(
  startingValues: readonly number[],
  delta: number,
  min = 0,
  max = 100,
): number[] {
  return startingValues.map((value) => Math.min(max, Math.max(min, value + delta)));
}

/** Contrast is available only after a successful read from an external monitor. */
export function hasMonitorContrast(monitor: { internal: boolean; contrastPercent: number | null }): boolean {
  return !monitor.internal && monitor.contrastPercent !== null;
}

type Write = {
  percent: number;
  done: (applied: number | null) => void;
};

type Slot = {
  pending?: Write;
  running: boolean;
  lastStarted: number;
  timer?: ReturnType<typeof setTimeout>;
};

/** Delay from now until the latest pending write can start. */
export function brightnessWriteDelay(
  now: number,
  lastStarted: number,
  running: boolean,
  pending: boolean,
): number | null {
  return running || !pending ? null : Math.max(0, 100 - (now - lastStarted));
}

/** Each display has one in-flight write and one replaceable trailing value. */
export function createBrightnessQueue(write: (id: string, percent: number) => Promise<number>) {
  const slots = new Map<string, Slot>();
  const idleWaiters = new Set<() => void>();

  function isIdle() {
    return [...slots.values()].every((slot) => !slot.running && slot.pending === undefined);
  }

  function drain(id: string, slot: Slot) {
    const delay = brightnessWriteDelay(
      performance.now(), slot.lastStarted, slot.running, slot.pending !== undefined,
    );
    if (slot.timer !== undefined || (delay === null && slot.running)) return;
    if (delay === null) {
      // Keep the cooldown across independent gestures as well as one drag.
      const remaining = brightnessWriteDelay(performance.now(), slot.lastStarted, false, true);
      slot.timer = setTimeout(() => {
        slot.timer = undefined;
        if (slot.pending) drain(id, slot);
        else slots.delete(id);
      }, remaining ?? 0);
      return;
    }
    if (delay > 0) {
      slot.timer = setTimeout(() => {
        slot.timer = undefined;
        drain(id, slot);
      }, delay);
      return;
    }
    const next = slot.pending;
    if (!next) return;
    slot.pending = undefined;
    slot.lastStarted = performance.now();
    slot.running = true;
    void write(id, next.percent)
      .then(next.done, () => next.done(null))
      .finally(() => {
        slot.running = false;
        drain(id, slot);
        if (isIdle()) {
          for (const resolve of idleWaiters) resolve();
          idleWaiters.clear();
        }
      });
  }

  const submit = (id: string, percent: number, done: Write["done"]) => {
    let slot = slots.get(id);
    if (!slot) {
      slot = { running: false, lastStarted: -Infinity };
      slots.set(id, slot);
    }
    slot.pending = { percent, done };
    drain(id, slot);
  };

  return Object.assign(submit, {
    whenIdle: () => isIdle() ? Promise.resolve() : new Promise<void>((resolve) => idleWaiters.add(resolve)),
  });
}
