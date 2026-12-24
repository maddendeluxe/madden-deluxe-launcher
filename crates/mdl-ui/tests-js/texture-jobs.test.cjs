// Texture jobs in the background, the page's part: after the texture check the
// page asks m09_texture_auto; with a downloader that runs with no window the job
// is shown on the Play page with Stop, polled until it ends, Update textures and
// Move textures here are not shown, and a failed job offers Try again. With an
// older downloader nothing changes. Runs madden.js itself.
// Run with `node --test crates/mdl-ui/tests-js/*.test.cjs`.
"use strict";
const test = require("node:test");
const assert = require("node:assert");
const { page, settle } = require("./page-harness.cjs");

const UPDATE = "A texture update is available (3 texture files changed). Update textures opens the texture downloader, which downloads only the files that changed.";
const text = (p, id) => p.document.getElementById(id).textContent;
const hidden = (p, id) => p.document.getElementById(id).hidden;
const drawn = async () => { for (let i = 0; i < 8; i++) await settle(); };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

const RUNNING = { background: true, running: true, state: "running", sentence: "Downloading textures: 10 of 100 files (10%)", self_update: null, retry: false };
const DONE = { background: true, running: false, state: "done", sentence: "The textures for Deluxe 0.7 are installed.", self_update: null, retry: false };
const FAILED = { background: true, running: false, state: "failed", sentence: "The textures for Deluxe 0.7 were not installed. Not enough free space.", self_update: null, retry: true };

test("a background job is shown with Stop, and the update offer's button is not", async () => {
  let asked = 0;
  const p = page({
    m09_state: () => ({}),
    m09_texture_check: () => ({ update: UPDATE, below_minimum: null, note: null }),
    // Running when first asked; the poll then finds it done, so the test ends.
    m09_texture_auto: () => (asked++ === 0 ? RUNNING : DONE),
    m09_texture_job: () => DONE,
  });
  await drawn();
  assert.ok(p.calls.some((c) => c.cmd === "m09_texture_auto" && c.args.force === false), "asked after the check, not forced");
  assert.strictEqual(text(p, "texture-job"), RUNNING.sentence);
  assert.strictEqual(hidden(p, "texture-job-stop"), false);
  assert.strictEqual(hidden(p, "texture-update"), true, "the job does the update");
  assert.strictEqual(text(p, "play-textures-update"), "");
  assert.strictEqual(text(p, "texture-status"), UPDATE, "Settings still says what the check found");
});

test("the page follows the job until it ends, then draws itself again", async () => {
  let polls = 0;
  const p = page({
    m09_state: () => ({}),
    m09_texture_check: () => ({ update: null, below_minimum: null, note: null }),
    m09_texture_auto: () => (polls === 0 ? RUNNING : DONE),
    m09_texture_job: () => { polls += 1; return DONE; },
  });
  await drawn();
  const states = p.calls.filter((c) => c.cmd === "m09_state").length;
  await wait(1800);
  await drawn();
  assert.ok(polls >= 1, "polled while it ran");
  assert.strictEqual(text(p, "texture-job"), DONE.sentence);
  assert.strictEqual(hidden(p, "texture-job-stop"), true);
  assert.ok(p.calls.filter((c) => c.cmd === "m09_state").length > states, "the page drew itself again when the job ended");
});

test("Stop stops it, and a failed job offers Try again, which forces a new one", async () => {
  const p = page({
    m09_state: () => ({}),
    m09_texture_check: () => ({ update: null, below_minimum: null, note: null }),
    m09_texture_auto: (a) => (a.force ? RUNNING : FAILED),
    m09_texture_job: () => RUNNING,
    m09_texture_job_stop: () => ({ ...FAILED, state: "stopped", sentence: "The texture job was stopped." }),
  });
  await drawn();
  assert.strictEqual(text(p, "texture-job"), FAILED.sentence);
  assert.strictEqual(hidden(p, "texture-job-retry"), false);
  assert.strictEqual(hidden(p, "texture-job-stop"), true);
  p.document.getElementById("texture-job-retry").click();
  await drawn();
  assert.ok(p.calls.some((c) => c.cmd === "m09_texture_auto" && c.args.force === true), "Try again forces it");
  assert.strictEqual(hidden(p, "texture-job-stop"), false);
  p.document.getElementById("texture-job-stop").click();
  await drawn();
  assert.ok(p.calls.some((c) => c.cmd === "m09_texture_job_stop"));
  assert.strictEqual(text(p, "texture-job"), "The texture job was stopped.");
});

test("with an older downloader the page is as before", async () => {
  const p = page({
    m09_state: () => ({}),
    m09_texture_check: () => ({ update: UPDATE, below_minimum: null, note: null }),
    m09_texture_auto: () => ({ background: false, running: false, state: null, sentence: null, self_update: null, retry: false }),
  });
  await drawn();
  assert.strictEqual(text(p, "play-textures-update"), UPDATE);
  assert.strictEqual(hidden(p, "texture-update"), false);
  assert.strictEqual(text(p, "texture-job"), "");
  assert.strictEqual(hidden(p, "texture-job-stop"), true);
});

const NONE = { background: true, running: false, state: null, sentence: null, self_update: null, retry: false };
// First run finished: the Play page and Settings are drawn only then.
const READY_STATE = { stage: "ready", stages: [], mods: [] };

test("a first install is offered with its size; Install starts it, Not now hides it until the next start", async () => {
  const p = page({
    m09_state: () => READY_STATE,
    m09_texture_check: () => ({ update: null, below_minimum: null, note: null }),
    m09_texture_auto: (a) => (a.force ? DONE : { ...NONE, offer: "The Deluxe 0.7 textures are not installed yet (about 3 GB to download).", offer_kind: "install" }),
  });
  await drawn();
  assert.strictEqual(text(p, "texture-job"), "The Deluxe 0.7 textures are not installed yet (about 3 GB to download).");
  assert.strictEqual(hidden(p, "texture-job-go"), false);
  assert.strictEqual(text(p, "texture-job-go"), "Install textures");
  assert.strictEqual(hidden(p, "texture-job-later"), false);
  assert.ok(!p.calls.some((c) => c.cmd === "m09_texture_auto" && c.args.force), "nothing started without the player");
  p.document.getElementById("texture-job-later").click();
  await drawn();
  assert.strictEqual(hidden(p, "texture-job-go"), true);
  assert.strictEqual(text(p, "texture-job"), "You can play without textures. The launcher asks again the next time it opens.");
  p.document.getElementById("texture-job-go").click();
  await drawn();
});

test("Install textures starts the install", async () => {
  const p = page({
    m09_state: () => READY_STATE,
    m09_texture_check: () => ({ update: null, below_minimum: null, note: null }),
    m09_texture_auto: (a) => (a.force ? DONE : { ...NONE, offer: "The Deluxe 0.7 textures are not installed yet (about 3 GB to download).", offer_kind: "install" }),
  });
  await drawn();
  p.document.getElementById("texture-job-go").click();
  await drawn();
  assert.ok(p.calls.some((c) => c.cmd === "m09_texture_auto" && c.args.force === true));
  assert.strictEqual(text(p, "texture-job"), DONE.sentence);
});

test("with Ask me first an update is offered with Update textures, and no Not now", async () => {
  const p = page({
    m09_state: () => READY_STATE,
    m09_texture_check: () => ({ update: UPDATE, below_minimum: null, note: null }),
    m09_texture_auto: () => ({ ...NONE, offer: UPDATE, offer_kind: "update" }),
  });
  await drawn();
  assert.strictEqual(text(p, "texture-job"), UPDATE);
  assert.strictEqual(text(p, "texture-job-go"), "Update textures");
  assert.strictEqual(hidden(p, "texture-job-later"), true);
});

test("Settings shows the texture-update choice and saves it", async () => {
  const p = page({
    m09_state: () => ({ ...READY_STATE, texture_updates_automatic: false }),
    m09_texture_check: () => ({ update: null, below_minimum: null, note: null }),
    m09_texture_updates: (a) => a.automatic,
  });
  await drawn();
  assert.strictEqual(text(p, "texture-updates-now"), "Ask me first");
  p.document.getElementById("texture-updates-auto").click();
  await drawn();
  assert.ok(p.calls.some((c) => c.cmd === "m09_texture_updates" && c.args.automatic === true));
  assert.strictEqual(text(p, "texture-updates-now"), "Update them by themselves");
});
