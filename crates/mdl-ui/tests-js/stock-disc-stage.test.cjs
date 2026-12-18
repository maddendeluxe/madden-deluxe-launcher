// The window's stock disc stage: once the disc command succeeded, the page
// installs the release's roster card (m09_roster_card), and the disc field
// starts empty. Runs madden.js itself, with a small stand-in for the page and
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
  const document = {
    body: new Node("body"),
    activeElement: null,
    createElement: (tag) => new Node(tag),
    getElementById: (id) => fixed[id] || fixed.setup.find(id),
    querySelectorAll: () => [],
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
  return { document, calls };
}

const settle = () => new Promise((r) => setTimeout(r, 0));
const STAGES = ["welcome", "emulator", "stock_disc", "bios_folder", "memory_cards", "controller_setup", "updates", "preparation", "completion"];
const at = (stage) => ({ stage, stages: STAGES, position: STAGES.indexOf(stage) + 1, total: STAGES.length, suggested_cards: [] });

test("the stock disc stage installs the release's roster card after the disc command, and the field starts empty", async () => {
  const p = page({
    m09_state: () => at("stock_disc"),
    m09_stock_disc: () => at("bios_folder"),
    m09_roster_card: () => "Installed the roster card M09Deluxe-September.ps2 in slot 1.",
  });
  await settle();
  const input = p.document.getElementById("path");
  assert.ok(input, "the stock disc stage draws its path field");
  assert.strictEqual(input.value, "", "the disc field holds no suggestion (never a function's text)");
  input.value = "/discs/Madden NFL 09 (USA).iso";
  p.document.getElementById("continue").click();
  for (let i = 0; i < 5; i++) await settle();
  assert.deepStrictEqual(p.calls.map((c) => c.cmd), ["m09_state", "m09_stock_disc", "m09_roster_card"]);
  // The page's objects come from its own context, so compare the value, not the object.
  assert.deepStrictEqual(Object.keys(p.calls[1].args), ["path"]);
  assert.strictEqual(p.calls[1].args.path, "/discs/Madden NFL 09 (USA).iso");
  assert.strictEqual(p.document.getElementById("note").textContent, "Installed the roster card M09Deluxe-September.ps2 in slot 1.");
});

test("a failed disc command installs no roster card", async () => {
  const p = page({
    m09_state: () => at("stock_disc"),
    m09_stock_disc: () => { throw "That is not a stock Madden NFL 09 (USA) disc."; },
    m09_roster_card: () => "should not run",
  });
  await settle();
  p.document.getElementById("path").value = "/discs/other.iso";
  p.document.getElementById("continue").click();
  for (let i = 0; i < 5; i++) await settle();
  assert.deepStrictEqual(p.calls.map((c) => c.cmd), ["m09_state", "m09_stock_disc"]);
  assert.strictEqual(p.document.getElementById("error").textContent, "That is not a stock Madden NFL 09 (USA) disc.");
});
