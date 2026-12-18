// The window's side of the ejected memory card slot ("yes go with c"): the core answers an install with the question; the window puts it
// with Yes and No. Run with `node --test crates/mdl-ui/tests-js/*.cjs` (Node 22 takes
// files, not a folder).
"use strict";
const test = require("node:test");
const assert = require("node:assert");
const slot = require("../ui/ejected-slot.js");

// The core's two questions, word for word (version_files EJECTED_SLOT_1_QUESTION
// and EJECTED_SLOT_2_QUESTION).
const Q1 = "Slot 1 has no card (it was ejected). Put the new roster card there?";
const Q2 = "Slot 2 has no card (it was ejected). Put the new roster card there?";

test("the core's question names its slot; anything else is not the question", () => {
  assert.strictEqual(slot.slotOf(Q1), 1);
  assert.strictEqual(slot.slotOf(Q2), 2);
  assert.strictEqual(slot.slotOf(new Error(Q2).message), 2);
  for (const other of ["Both memory card slots already hold a card.", "Slot 3 has no card (it was ejected). Put the new roster card there?", "", null]) {
    assert.strictEqual(slot.slotOf(other), null, String(other));
  }
});

test("Yes runs the install again with the ejected slot allowed", async () => {
  const calls = [];
  const call = async (args) => { calls.push(args); if (!args.useEjectedSlot) throw Q2; return "installed"; };
  const asked = [];
  const r = await slot.answer(call, { version: "0.6.1" }, async (q) => { asked.push(q); return true; });
  assert.deepStrictEqual(asked, [Q2]);
  assert.deepStrictEqual(calls, [{ version: "0.6.1" }, { version: "0.6.1", useEjectedSlot: true }]);
  assert.deepStrictEqual(r, { value: "installed" });
});

test("No leaves the slot empty and says the card was not installed", async () => {
  let n = 0;
  const call = async () => { n += 1; throw Q1; };
  const r = await slot.answer(call, {}, async () => false);
  assert.strictEqual(n, 1, "nothing is run again on No");
  assert.deepStrictEqual(r, { left: "Slot 1 was left empty, so the new roster card was not installed." });
});

test("another refusal is passed on, and no question is put", async () => {
  let asked = false;
  await assert.rejects(slot.answer(async () => { throw "No memory card slot is free."; }, {}, async () => { asked = true; return true; }), /No memory card slot is free/);
  assert.strictEqual(asked, false);
});
