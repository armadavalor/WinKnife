/** Dashboard pins. Run with `npm run test:ui`. */
import assert from "node:assert/strict";
import { test } from "node:test";
import { DEFAULT_PINNED, movePinned, parsePinnedModules, pinnedModules, togglePinned } from "./pinnedModules.ts";

test("nothing or garbage stored gives the starter set; an empty list stays empty", () => {
  assert.deepEqual(parsePinnedModules(null), DEFAULT_PINNED);
  assert.deepEqual(parsePinnedModules("{"), DEFAULT_PINNED);
  assert.deepEqual(parsePinnedModules('{"a":1}'), DEFAULT_PINNED);
  assert.deepEqual(parsePinnedModules("[]"), []);
});

test("stored ids are kept in order, deduped, strings only", () => {
  assert.deepEqual(parsePinnedModules('["b","a",3,"b"]'), ["b", "a"]);
});

test("toggle appends when absent and removes when present", () => {
  assert.deepEqual(togglePinned(["a"], "b"), ["a", "b"]);
  assert.deepEqual(togglePinned(["a", "b"], "a"), ["b"]);
});

test("pinnedModules keeps pinned order and drops unknown ids", () => {
  const mods = [{ id: "a" }, { id: "b" }, { id: "c" }];
  assert.deepEqual(pinnedModules(mods, ["c", "x", "a"]), [{ id: "c" }, { id: "a" }]);
});

test("movePinned shifts one pin and clamps at both ends", () => {
  assert.deepEqual(movePinned(["a", "b", "c"], "c", -1), ["a", "c", "b"]);
  assert.deepEqual(movePinned(["a", "b", "c"], "a", -1), ["a", "b", "c"]);
  assert.deepEqual(movePinned(["a", "b", "c"], "a", 5), ["b", "c", "a"]);
  assert.deepEqual(movePinned(["a"], "x", 1), ["a"]);
});
