import assert from "node:assert/strict";
import { test } from "node:test";
import { brightnessWriteDelay, createBrightnessQueue } from "./brightnessQueue.ts";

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
