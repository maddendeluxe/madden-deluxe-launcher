// A refused action's reason stays on the page. Every command runs through
// run(), which clears the error line when an action starts; the page then
// refreshes (m09_state) through run() too, and before this fix that refresh
// cleared the error the action had just shown. With launcher 1.0.0, pressing
// Play while PenguinScreen2 was already running started no game, and the
// window said nothing. Runs madden.js itself.
// Run with `node --test crates/mdl-ui/tests-js/*.test.cjs`.
"use strict";
const test = require("node:test");
const assert = require("node:assert");
const { page, settle } = require("./page-harness.cjs");

const REFUSED = "Close PenguinScreen2 first, then try again.";
const shown = (p) => {
  const e = p.document.getElementById("error");
  return e.hidden ? "" : e.textContent;
};

test("a refused Play keeps its reason on the page after the refresh", async () => {
  const p = page({
    m09_state: () => ({}),
    m09_play: () => { throw REFUSED; },
  });
  await settle();
  p.document.getElementById("play-button").click();
  for (let i = 0; i < 6; i++) await settle();
  const cmds = p.calls.map((c) => c.cmd);
  assert.deepStrictEqual(cmds.slice(-2), ["m09_play", "m09_state"], "Play, then the refresh");
  assert.strictEqual(shown(p), REFUSED);
});

test("a refused folder change keeps its reason on the page after the refresh", async () => {
  const p = page({
    m09_state: () => ({}),
    m09_pick: () => "/somewhere",
    m09_pack_folder: () => { throw "That folder is the game's own folder, not a textures folder."; },
  });
  await settle();
  p.document.getElementById("pack-folder").click();
  for (let i = 0; i < 6; i++) await settle();
  assert.strictEqual(p.calls.map((c) => c.cmd).slice(-1)[0], "m09_state", "the page refreshed after it");
  assert.strictEqual(shown(p), "That folder is the game's own folder, not a textures folder.");
});

test("the next action clears the old reason", async () => {
  let refuse = true;
  const p = page({
    m09_state: () => ({}),
    m09_play: () => { if (refuse) throw REFUSED; return "The game closed normally after less than a minute."; },
  });
  await settle();
  p.document.getElementById("play-button").click();
  for (let i = 0; i < 6; i++) await settle();
  assert.strictEqual(shown(p), REFUSED);
  refuse = false;
  p.document.getElementById("play-button").click();
  for (let i = 0; i < 6; i++) await settle();
  assert.strictEqual(shown(p), "", "a Play that worked leaves no old error");
  assert.strictEqual(p.document.getElementById("play-result").textContent, "The game closed normally after less than a minute.");
});
