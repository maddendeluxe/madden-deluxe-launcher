// The texture downloader's sentence names the textures folder it was opened on.
// Seen on the Steam Machine (1.0.1 test build): after Change folder it still named
// the old folder, also after leaving the page and coming back. The window clears it
// with the two folder notes: on leaving the page and on every folder change.
// Run with `node --test crates/mdl-ui/tests-js/*.cjs`.
"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const js = fs.readFileSync(path.join(__dirname, "..", "ui", "madden.js"), "utf8");

// The body of the click handler of the element with this id (or of the nav buttons).
function handler(start) {
  const at = js.indexOf(start);
  assert.notStrictEqual(at, -1, `no handler starting ${start}`);
  const end = js.indexOf("\n});", at);
  return js.slice(at, end);
}

test("clearFolderNotes clears the downloader's sentence and both folder notes", () => {
  const body = handler("function clearFolderNotes()");
  for (const id of ["pack-folder-note", "own-ps2-note", "downloader-note", "texture-action-note"]) {
    assert.ok(body.includes(`"${id}"`), `${id} is not cleared: ${body}`);
  }
});

test("leaving the page and every folder change clear them", () => {
  for (const start of [
    'document.querySelectorAll("#nav button")',
    '$("own-ps2-folder").addEventListener',
    '$("own-ps2-usual").addEventListener',
    '$("pack-folder").addEventListener',
    '$("pack-folder-theirs").addEventListener',
  ]) {
    assert.ok(handler(start).includes("clearFolderNotes()"), `${start} does not clear the notes`);
  }
});
