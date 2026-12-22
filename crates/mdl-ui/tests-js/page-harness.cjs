// A stand-in page for running madden.js itself in a test: the same harness as
// stock-disc-stage.test.cjs, shared. Not a test file (no `.test.`), so
// `node --test crates/mdl-ui/tests-js/*.test.cjs` does not run it on its own.
"use strict";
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

module.exports = { page, settle };
