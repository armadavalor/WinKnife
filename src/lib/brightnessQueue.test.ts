import assert from "node:assert/strict";
import { test } from "node:test";
import { brightnessWriteDelay, createBrightnessQueue, groupBrightness, hasMonitorContrast, readSyncMode, relativeBrightness } from "./brightnessQueue.ts";

test("brightness starts at most once per 100 ms for a display", () => {
  assert.equal(brightnessWriteDelay(0, -Infinity, false, true), 0);
  assert.equal(brightnessWriteDelay(45, 0, false, true), 55);
  assert.equal(brightnessWriteDelay(100, 0, true, true), null);
  assert.equal(brightnessWriteDelay(100, 0, false, true), 0);
  assert.equal(brightnessWriteDelay(100, 0, false, false), null);
});

test("independent displays start together and the last drag value survives a slow write", async () => {
  const calls: [string, number][] = [];
  let finishFirst = () => {};
  const queue = createBrightnessQueue((id, percent) => {
    calls.push([id, percent]);
    if (id === "left" && percent === 10) {
      return new Promise((resolve) => { finishFirst = () => resolve(percent); });
    }
    return Promise.resolve(percent);
  });
  queue("left", 10, () => {});
  queue("left", 30, () => assert.fail("intermediate value was sent"));
  const last = new Promise((resolve) => queue("left", 75, resolve));
  queue("right", 50, () => {});
  assert.deepEqual(calls, [["left", 10], ["right", 50]]);
  finishFirst();
  assert.equal(await last, 75);
  assert.deepEqual(calls, [["left", 10], ["right", 50], ["left", 75]]);
});

test("relative brightness keeps offsets and restores a clipped display when the delta returns", () => {
  const baseline = [80, 45, 10];
  assert.deepEqual(relativeBrightness(baseline, 35), [100, 80, 45]);
  assert.deepEqual(relativeBrightness(baseline, 10), [90, 55, 20]);
  assert.deepEqual(relativeBrightness(baseline, -30), [50, 15, 0]);
  assert.deepEqual(relativeBrightness(baseline, 0), baseline);
  assert.deepEqual(relativeBrightness([20, 85], 15, 10, 90), [35, 90]);
});

test("contrast stays hidden when DDC contrast is unreadable or the panel is internal", () => {
  assert.equal(hasMonitorContrast({ internal: false, contrastPercent: null }), false);
  assert.equal(hasMonitorContrast({ internal: true, contrastPercent: 50 }), false);
  assert.equal(hasMonitorContrast({ internal: false, contrastPercent: 0 }), true);
});

test("profiles can wait for both the in-flight and final queued value", async () => {
  let finishFirst = () => {};
  const calls: number[] = [];
  const queue = createBrightnessQueue((_id, percent) => {
    calls.push(percent);
    if (percent === 10) {
      return new Promise((resolve) => { finishFirst = () => resolve(percent); });
    }
    return Promise.resolve(percent);
  });
  queue("display", 10, () => {});
  queue("display", 25, () => {});
  const idle = queue.whenIdle();
  finishFirst();
  await idle;
  assert.deepEqual(calls, [10, 25]);
});

test("the dashboard's one slider honours Equal and Keep differences", () => {
  assert.deepEqual(groupBrightness([60, 30], 80, "equal"), [80, 80]);
  assert.deepEqual(groupBrightness([60, 30], 80, "relative"), [80, 50]);
  assert.deepEqual(groupBrightness([60, 30], 10, "relative"), [10, 0]);
  assert.equal(readSyncMode("equal"), "equal");
  assert.equal(readSyncMode(null), "relative");
});
