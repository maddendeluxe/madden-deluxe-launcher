// The window's stock disc and memory card stages: the release's roster card
// (m09_roster_card) is installed once the memory card step succeeded, by a copy
// or by "Start with new cards", so the player's own cards are copied first.
// The stock disc step installs no card, and its field starts empty. Runs madden.js itself, with a small stand-in for the page and
// for the window's commands. Run with `node --test crates/mdl-ui/tests-js/*.cjs`
// (Node 22 takes files, not a folder).
"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const UI = path.join(__dirname, "..", "ui");

// Just enough of the DOM for madden.js: elements with attributes, children,
// click listeners, a text input whose value is a string, and lookup by id.
class Node {
  constructor(tag) {
    this.tag = tag; this.attrs = {}; this.children = []; this.listeners = {};
    this.textContent = ""; this.hidden = false; this.disabled = false; this.dataset = {};
    this._value = "";
    this.classList = { toggle() {}, add() {}, remove() {} };
  }
  get value() { return this._value; }
  set value(v) { this._value = String(v); } // a real input turns anything into text
  get id() { return this.attrs.id; }
  get childNodes() { return this.children; }
  setAttribute(k, v) { this.attrs[k] = String(v); }
  addEventListener(type, f) { (this.listeners[type] = this.listeners[type] || []).push(f); }
  append(...kids) { for (const k of kids) this.children.push(typeof k === "string" ? Object.assign(new Node("#text"), { textContent: k }) : k); }
  replaceChildren(...kids) { this.children = []; this.append(...kids); }
  remove() {}
  focus() {}
  scrollIntoView() {}
  click() { for (const f of this.listeners.click || []) f({ preventDefault() {} }); }
  find(id) {
    if (this.id === id) return this;
    for (const c of this.children) { const f = c.find && c.find(id); if (f) return f; }
    return null;
  }
}

// Every id the real page has, read from madden.html, so the stand-in never
// falls behind the page.
const PAGE_IDS = [...fs.readFileSync(path.join(UI, "madden.html"), "utf8").matchAll(/\bid="([^"]+)"/g)].map((m) => m[1]);

function page(commands) {
  const fixed = {};
  for (const id of PAGE_IDS) {
    fixed[id] = new Node("div"); fixed[id].attrs.id = id;
  }
  // The page buttons, as madden.html has them (found by `#nav button`).
  const navButtons = ["play", "settings", "mods"].map((name) => { const b = new Node("button"); b.dataset.page = name; return b; });
  const document = {
    body: new Node("body"),
    activeElement: null,
    createElement: (tag) => new Node(tag),
    getElementById: (id) => fixed[id] || fixed.setup.find(id),
    querySelectorAll: (sel) => (sel === "#nav button" ? navButtons : []),
  };
  // The page also checks for updates when it opens. Only the commands a test
  // stands in for are recorded; any other is refused, as a window with no
  // such command would.
  const calls = [];
  const invoke = async (cmd, args) => {
    if (cmd in commands) calls.push({ cmd, args });
    if (!(cmd in commands)) throw new Error("no stand-in for " + cmd);
    return commands[cmd](args);
  };
  const ctx = { window: { __TAURI__: { core: { invoke } } }, document, console, setTimeout, Promise };
  ctx.window.document = document;
  vm.createContext(ctx);
  for (const f of ["ejected-slot.js", "madden.js"]) vm.runInContext(fs.readFileSync(path.join(UI, f), "utf8"), ctx, { filename: f });
  return { document, calls, clickPage: (name) => navButtons.find((b) => b.dataset.page === name).click() };
}

const settle = () => new Promise((r) => setTimeout(r, 0));
const STAGES = ["welcome", "emulator", "stock_disc", "bios_folder", "memory_cards", "controller_setup", "updates", "preparation", "completion"];
// As the window's state has them: the controller step draws `pads`.
const at = (stage) => ({ stage, stages: STAGES, position: STAGES.indexOf(stage) + 1, total: STAGES.length, suggested_cards: [], pads: [] });

test("the stock disc stage installs no roster card, and the field starts empty", async () => {
  const p = page({
    m09_state: () => at("stock_disc"),
    m09_stock_disc: () => at("bios_folder"),
    m09_roster_card: () => "should not run here",
  });
  await settle();
  const input = p.document.getElementById("path");
  assert.ok(input, "the stock disc stage draws its path field");
  assert.strictEqual(input.value, "", "the disc field holds no suggestion (never a function's text)");
  input.value = "/discs/Madden NFL 09 (USA).iso";
  p.document.getElementById("continue").click();
  for (let i = 0; i < 5; i++) await settle();
  assert.deepStrictEqual(p.calls.map((c) => c.cmd), ["m09_state", "m09_stock_disc"]);
  // The page's objects come from its own context, so compare the value, not the object.
  assert.deepStrictEqual(Object.keys(p.calls[1].args), ["path"]);
  assert.strictEqual(p.calls[1].args.path, "/discs/Madden NFL 09 (USA).iso");
});

test("the memory card step copies the player's cards first, then installs the roster card", async () => {
  const p = page({
    m09_state: () => at("memory_cards"),
    m09_memory_cards: () => at("controller_setup"),
    m09_roster_card: () => "Installed the roster card M09Deluxe.ps2 in slot 2.",
  });
  await settle();
  p.document.getElementById("path").value = "/cards";
  p.document.getElementById("continue").click();
  for (let i = 0; i < 5; i++) await settle();
  assert.deepStrictEqual(p.calls.map((c) => c.cmd), ["m09_state", "m09_memory_cards", "m09_roster_card"]);
  assert.strictEqual(p.calls[1].args.from, "/cards");
  assert.strictEqual(p.document.getElementById("note").textContent, "Installed the roster card M09Deluxe.ps2 in slot 2.");
});

test("starting with new cards also installs the roster card", async () => {
  const p = page({
    m09_state: () => at("memory_cards"),
    m09_memory_cards: () => at("controller_setup"),
    m09_roster_card: () => "Installed the roster card M09Deluxe.ps2 in slot 1.",
  });
  await settle();
  p.document.getElementById("skip").click();
  for (let i = 0; i < 5; i++) await settle();
  assert.deepStrictEqual(p.calls.map((c) => c.cmd), ["m09_state", "m09_memory_cards", "m09_roster_card"]);
  assert.strictEqual(p.calls[1].args.from, null);
});

test("a failed memory card copy installs no roster card", async () => {
  const p = page({
    m09_state: () => at("memory_cards"),
    m09_memory_cards: () => { throw "/cards holds no memory cards (.ps2 files)."; },
    m09_roster_card: () => "should not run",
  });
  await settle();
  p.document.getElementById("path").value = "/cards";
  p.document.getElementById("continue").click();
  for (let i = 0; i < 5; i++) await settle();
  assert.deepStrictEqual(p.calls.map((c) => c.cmd), ["m09_state", "m09_memory_cards"]);
  assert.strictEqual(p.document.getElementById("error").textContent, "/cards holds no memory cards (.ps2 files).");
});

test("Settings can install the roster card again", async () => {
  const p = page({
    m09_state: () => ({ ...at("completion"), stage: "done" }),
    m09_roster_card: () => "Installed the roster card M09Deluxe.ps2 in slot 1.",
  });
  await settle();
  p.document.getElementById("roster-card").click();
  for (let i = 0; i < 5; i++) await settle();
  assert.ok(p.calls.some((c) => c.cmd === "m09_roster_card"), "the button runs the roster card command");
  assert.strictEqual(p.document.getElementById("roster-note").textContent, "Installed the roster card M09Deluxe.ps2 in slot 1.");
});

// The Mods page's cheats list (it shares this file's stand-in page).
test("a cheat switch's message stays after the list reloads, with the list's own note", async () => {
  let on = false;
  const list = () => ({
    cheats: [{ id: "fix_FantasyChallenge", title: "Fantasy Challenge fix", about: "", test: false, on, yours: false }],
    off_for_this_game: false,
    note: on ? "Removed, because the release no longer has them: first-person." : null,
  });
  const p = page({
    m09_state: () => ({ ...at("completion"), stage: "done" }),
    m09_cheats: list,
    m09_cheats_apply: (a) => { on = a.on.includes("fix_FantasyChallenge"); return "On: Fantasy Challenge fix."; },
  });
  await settle();
  p.document.getElementById("cheats-load").click();
  for (let i = 0; i < 5; i++) await settle();
  assert.strictEqual(p.document.getElementById("cheats-note").textContent, "", "no note before a switch");
  const sw = p.document.getElementById("cheats").children[0].children[1];
  assert.strictEqual(sw.attrs["data-cheat"], "fix_FantasyChallenge");
  sw.click();
  for (let i = 0; i < 8; i++) await settle();
  const apply = p.calls.find((c) => c.cmd === "m09_cheats_apply");
  assert.deepStrictEqual([...apply.args.on], ["fix_FantasyChallenge"]);
  assert.strictEqual(p.document.getElementById("cheats-note").textContent,
    "On: Fantasy Challenge fix. Removed, because the release no longer has them: first-person.");
});

// The page buttons read the window's state again, so mods a texture pack
// installed while the launcher was open appear on the Mods page.
test("opening a page reads the launcher's state again", async () => {
  let mods = [];
  const done = () => ({ ...at("completion"), stage: "ready", mods, deluxe_version: "0.7" });
  const p = page({ m09_state: done });
  await settle();
  assert.strictEqual(p.document.getElementById("mods").children.length, 0, "no mods at first");
  mods = [{ name: "Divisional Field", on: false }];
  const before = p.calls.filter((c) => c.cmd === "m09_state").length;
  p.clickPage("mods");
  for (let i = 0; i < 5; i++) await settle();
  assert.strictEqual(p.calls.filter((c) => c.cmd === "m09_state").length, before + 1);
  assert.strictEqual(p.document.getElementById("mods").children.length, 1, "the mod installed meanwhile is listed");
});
