// Texture-release design (decided 2026-12-21), the page's part: after the page is
// drawn it asks m09_texture_check quietly; an update or a too-old pack is said on
// the Play page with Update textures, a failed check is said only in Settings and
// never as an error; when the playing version has no pack and another version
// has, Move textures here is offered. Runs madden.js itself.
// Run with `node --test crates/mdl-ui/tests-js/*.test.cjs`.
"use strict";
const test = require("node:test");
const assert = require("node:assert");
const { page, settle } = require("./page-harness.cjs");

const UPDATE = "A texture update is available (3 texture files changed). Update textures opens the texture downloader, which downloads only the files that changed.";
const BELOW = "Deluxe 0.8 needs newer textures than the ones installed. Press Update textures before you play; the texture downloader downloads only the files that changed.";
const CARRY = "Deluxe 0.8 has no texture pack yet. The textures you have are for Deluxe 0.7.";

const text = (p, id) => p.document.getElementById(id).textContent;
const hidden = (p, id) => p.document.getElementById(id).hidden;
const errorShown = (p) => { const e = p.document.getElementById("error"); return e.hidden ? "" : e.textContent; };
const drawn = async () => { for (let i = 0; i < 6; i++) await settle(); };
// First run finished: the Play page and its lines are drawn only then.
const READY = { stage: "ready", stages: [], mods: [] };

test("an available update is said on the Play page and in Settings, and Update textures opens the downloader", async () => {
  const p = page({
    m09_state: () => ({}),
    m09_texture_check: () => ({ update: UPDATE, below_minimum: null, note: null }),
    m09_texture_downloader: () => "The texture downloader v2.0.8 is open.",
  });
  await drawn();
  assert.strictEqual(text(p, "play-textures-update"), UPDATE);
  assert.strictEqual(text(p, "texture-status"), UPDATE);
  assert.strictEqual(hidden(p, "texture-update"), false);
  p.document.getElementById("texture-update").click();
  await drawn();
  assert.ok(p.calls.some((c) => c.cmd === "m09_texture_downloader"), "Update textures runs the downloader command");
  assert.strictEqual(text(p, "texture-action-note"), "The texture downloader v2.0.8 is open.");
});

test("textures below the version's minimum are said before an update", async () => {
  const p = page({
    m09_state: () => ({}),
    m09_texture_check: () => ({ update: UPDATE, below_minimum: BELOW, note: null }),
  });
  await drawn();
  assert.strictEqual(text(p, "play-textures-update"), BELOW);
  assert.strictEqual(hidden(p, "texture-update"), false);
});

test("a check that could not be made is said quietly in Settings, never as an error", async () => {
  const p = page({
    m09_state: () => ({}),
    m09_texture_check: () => ({ update: null, below_minimum: null, note: "Whether a texture update is available could not be checked." }),
  });
  await drawn();
  assert.strictEqual(text(p, "play-textures-update"), "");
  assert.strictEqual(text(p, "texture-status"), "Whether a texture update is available could not be checked.");
  assert.strictEqual(hidden(p, "texture-update"), true);
  assert.strictEqual(errorShown(p), "");
  const failing = page({ m09_state: () => ({}), m09_texture_check: () => { throw "offline"; } });
  await drawn();
  assert.strictEqual(errorShown(failing), "", "a failed check is no error");
  assert.strictEqual(text(failing, "play-textures-update"), "");
});

test("another version's textures are offered with Move textures here, which runs the carry", async () => {
  const p = page({
    m09_state: () => ({ ...READY, texture_carry_from: "madden09deluxe-0-7", texture_carry_note: CARRY }),
    m09_texture_check: () => ({ update: null, below_minimum: null, note: null }),
    m09_texture_carry: () => "The textures were moved to Deluxe 0.8.",
  });
  await drawn();
  assert.strictEqual(text(p, "play-textures-carry"), CARRY);
  assert.strictEqual(hidden(p, "texture-carry"), false);
  assert.strictEqual(hidden(p, "texture-update"), true);
  p.document.getElementById("texture-carry").click();
  await drawn();
  assert.ok(p.calls.some((c) => c.cmd === "m09_texture_carry"));
  assert.strictEqual(text(p, "texture-action-note"), "The textures were moved to Deluxe 0.8.");
  // The sentence must not stay after leaving the page and coming back.
  p.clickPage("settings");
  await drawn();
  assert.strictEqual(text(p, "texture-action-note"), "", "leaving the page clears the result");
});

test("no offer when the version has its pack and nothing changed", async () => {
  const p = page({
    m09_state: () => ({ ...READY }),
    m09_texture_check: () => ({ update: null, below_minimum: null, note: null }),
  });
  await drawn();
  assert.strictEqual(hidden(p, "texture-carry"), true);
  assert.strictEqual(hidden(p, "texture-update"), true);
  assert.strictEqual(text(p, "play-textures-carry"), "");
});
