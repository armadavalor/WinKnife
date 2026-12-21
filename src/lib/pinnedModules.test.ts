/** Dashboard pins. Run with `npm run test:ui`. */
import assert from "node:assert/strict";
import { test } from "node:test";
import { DEFAULT_PINNED, movePinnedTo, parsePinnedModules, pinnedModules, togglePinned } from "./pinnedModules.ts";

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

test("movePinnedTo takes the target's place from either side", () => {
  assert.deepEqual(movePinnedTo(["a", "b", "c"], "a", "c"), ["b", "c", "a"]);
  assert.deepEqual(movePinnedTo(["a", "b", "c"], "c", "a"), ["c", "a", "b"]);
  assert.deepEqual(movePinnedTo(["a", "b", "c", "d"], "b", "c"), ["a", "c", "b", "d"]);
  assert.deepEqual(movePinnedTo(["a", "b", "c", "d"], "c", "b"), ["a", "c", "b", "d"]);
});

test("movePinnedTo ignores unknown ids and a drop on itself", () => {
  assert.deepEqual(movePinnedTo(["a", "b"], "x", "a"), ["a", "b"]);
  assert.deepEqual(movePinnedTo(["a", "b"], "a", "x"), ["a", "b"]);
  assert.deepEqual(movePinnedTo(["a", "b"], "b", "b"), ["a", "b"]);
});
