// The Madden 09 Deluxe window: first run, Play, Settings, Mods. Every action is a
// command in src/madden.rs; this page only draws what they return.
"use strict";
const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args || {});
const $ = (id) => document.getElementById(id);
const el = (tag, attrs, ...kids) => {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) { if (k === "on") e.addEventListener("click", v); else e.setAttribute(k, v); }
  for (const k of kids) e.append(k);
  return e;
};
const NAMES = { welcome: "Welcome", emulator: "PenguinScreen2", stock_disc: "Stock disc", bios_folder: "BIOS folder",
  memory_cards: "Memory cards", controller_setup: "Controller", updates: "Updates", preparation: "Preparing", completion: "Ready" };
const TITLES = { play: "Play", settings: "Settings", mods: "Mods" };
let state = null, page = "play";

function size(bytes) {
  return bytes >= 1e9 ? (bytes / 1e9).toFixed(1) + " GB" : bytes >= 1e6 ? (bytes / 1e6).toFixed(1) + " MB" : Math.ceil(bytes / 1e3) + " KB";
}

// The message sits below the page's panels: bring it into view, or a refusal
// after a long step goes unseen.
function showError(e) { const p = $("error"); p.textContent = e ? String(e) : ""; p.hidden = !e; if (e) p.scrollIntoView({ block: "nearest" }); }

// A Yes/No question in the page, for the core's questions (the ejected memory
// card slot): resolves true on Yes, false on No or Escape.
function askYesNo(question) {
  return new Promise((resolve) => {
    const yes = el("button", { type: "button", class: "primary" }, "Yes");
    const no = el("button", { type: "button" }, "No");
    const d = el("dialog", { "aria-label": question }, el("p", {}, question), el("div", { class: "row" }, yes, no));
    const done = (v) => { d.close(); d.remove(); resolve(v); };
    yes.addEventListener("click", () => done(true)); no.addEventListener("click", () => done(false));
    d.addEventListener("cancel", (e) => { e.preventDefault(); done(false); });
    document.body.append(d); d.showModal(); yes.focus();
  });
}

// Right after the memory card step: the release's roster card goes into the
// launcher's PenguinScreen2 folder before its first boot. After the player's
// own cards are copied, so a card of theirs with the roster card's name is
// copied in and kept (the install then says so), and the roster card takes a
// slot their cards leave free. `run` puts the core's ejected-slot question,
// if the install asks it. Settings has a button to try it again.
async function rosterCard() {
  $("note").textContent = "Installing the release's roster card…";
  const r = await run("m09_roster_card", {});
  $("note").textContent = typeof r === "string" ? r : "";
}

// Run one command. An action clears the error line when it starts; a refresh
// after it (`keepError`) leaves the error the action just showed, which is
// often the only word of why it did nothing (a refused Play).
async function run(cmd, args, button, keepError) {
  if (!keepError) showError(null);
  if (button) { button.disabled = true; button.dataset.label = button.textContent; button.textContent = "Working…"; }
  try {
    // A command that installs the roster card may answer with the ejected
    // slot question: Yes runs it again with the slot allowed, No says the
    // card was not installed.
    const a = await M09EjectedSlot.answer((x) => invoke(cmd, x), args || {}, askYesNo);
    if (a.left) { showError(a.left); return null; }
    const r = a.value; if (r && typeof r === "object" && "stage" in r) { state = r; draw(); } return r;
  }
  catch (e) { showError(e); return null; }
  finally { if (button) { button.disabled = false; button.textContent = button.dataset.label; } }
}

// `after(result)` runs once the step's command succeeded.
function choose(kind, cmd, argName, label, suggestion, after) {
  const input = el("input", { type: "text", id: "path", placeholder: label, "aria-label": label });
  if (suggestion) input.value = suggestion;
  const browse = el("button", { type: "button", on: async () => { const p = await invoke("m09_pick", { kind }); if (p) input.value = p; } }, "Browse…");
  const go = el("button", { type: "button", class: "primary", id: "continue" }, "Continue");
  go.addEventListener("click", async () => { const r = await run(cmd, { [argName]: input.value.trim() }, go); if (r && after) await after(r); });
  input.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); go.click(); } });
  return el("div", {}, el("div", { class: "row" }, input, browse), el("div", { class: "row" }, go));
}

function setupScreen(s) {
  const steps = el("ol", { class: "steps" }, ...s.stages.map((st) => el("li", { class: st === s.stage ? "now" : "" }, NAMES[st] || st)));
  const box = el("div", {}, steps);
  const p = (t) => el("p", { class: "muted" }, t);
  switch (s.stage) {
    case "welcome":
      box.append(el("h2", {}, "Welcome"), p("A few steps: PenguinScreen2, your own stock Madden NFL 09 disc, your PlayStation 2 BIOS folder, and, if you have them, your memory cards. Your progress is saved."));
      { const b = el("button", { type: "button", class: "primary", id: "continue" }, "Get started"); b.addEventListener("click", () => run("m09_welcome", {}, b)); box.append(b); }
      break;
    case "emulator":
      box.append(el("h2", {}, "PenguinScreen2"), p("The game runs in PenguinScreen2. The launcher can download the newest release for you and check it against the release's checksums, or you can choose a PenguinScreen2 you already have: pscreen2-qt.exe on Windows, the AppImage on Linux. Either way, the launcher keeps its settings in its own folder, never in your PenguinScreen2 profile."));
      {
        const dl = el("button", { type: "button", class: "primary", id: "ps2-download" }, "Download PenguinScreen2 for me");
        const note = el("span", { class: "note", role: "status" });
        dl.addEventListener("click", async () => {
          note.textContent = "Downloading and checking PenguinScreen2… this can take a few minutes.";
          const r = await run("m09_ps2_first_run", {}, dl);
          note.textContent = r ? "" : "Not downloaded. The reason is shown below.";
        });
        box.append(el("div", { class: "row" }, dl, note), p("Or choose one you have:"));
      }
      box.append(choose("emulator", "m09_choose_emulator", "path", "PenguinScreen2 program"));
      break;
    case "stock_disc":
      box.append(el("h2", {}, "Your stock disc"), p("Choose your own, unmodified Madden NFL 09 (USA) disc image. It is only read. The newest Deluxe version is downloaded as a patch and built from it into its own file; nothing you already have is overwritten. This takes a few minutes."),
        choose("stock", "m09_stock_disc", "path", "Stock Madden NFL 09 ISO"));
      break;
    case "bios_folder":
      box.append(el("h2", {}, "BIOS folder"), p("Choose the folder holding your own PlayStation 2 BIOS. The launcher copies the BIOS file into its own folder, so yours is only read."),
        choose("bios", "m09_bios_folder", "path", "BIOS folder", s.suggested_bios));
      break;
    case "memory_cards": {
      box.append(el("h2", {}, "Memory cards (optional)"), p("Copy the memory cards you already have (.ps2 files) into the launcher's folder, " + s.cards_folder + ". A card already there is never replaced."));
      box.append(choose("cards", "m09_memory_cards", "from", "Folder holding your .ps2 memory cards", s.suggested_cards[0], rosterCard));
      const skip = el("button", { type: "button", id: "skip" }, "Start with new cards");
      skip.addEventListener("click", async () => { const r = await run("m09_memory_cards", { from: null }, skip); if (r) await rosterCard(); });
      box.append(skip);
      break;
    }
    case "controller_setup": {
      box.append(el("h2", {}, "Controller"));
      if (s.pads.length) box.append(p("Port 1 will be " + s.pads[0].device + " (" + s.pads[0].name + "). The launcher writes PenguinScreen2's own layout for it every time you press Play."));
      else box.append(p(s.pad_note || "No controller found."));
      const b = el("button", { type: "button", class: "primary", id: "continue" }, s.pads.length ? "Use this controller" : "Continue without one");
      b.addEventListener("click", () => run("m09_controller", {}, b)); box.append(b);
      break;
    }
    case "updates": {
      box.append(el("h2", {}, "Updates"), p("Should the launcher install its own updates by itself, or ask first? When it asks, Settings shows an Update button. Your saves, settings and Deluxe versions are never touched by an update."));
      const ask = el("button", { type: "button", class: "primary", id: "continue" }, "Ask me first");
      ask.addEventListener("click", () => run("m09_updates", { automatic: false }, ask));
      const auto = el("button", { type: "button" }, "Install them by themselves");
      auto.addEventListener("click", () => run("m09_updates", { automatic: true }, auto));
      box.append(el("div", { class: "row" }, ask, auto));
      // The Deluxe textures' updates: saved at once; the launcher question above moves setup on.
      const texNow = el("span", { class: "muted" }, s.texture_updates_automatic === false ? "Ask me first" : "Update them by themselves");
      const texChoose = (automatic, b) => run("m09_texture_updates", { automatic }, b).then((r) => { if (r !== null) texNow.textContent = r ? "Update them by themselves" : "Ask me first"; });
      const texAuto = el("button", { type: "button" }, "Update them by themselves");
      texAuto.addEventListener("click", () => texChoose(true, texAuto));
      const texAsk = el("button", { type: "button" }, "Ask me first");
      texAsk.addEventListener("click", () => texChoose(false, texAsk));
      box.append(p("And the Deluxe textures: should their updates install by themselves, or ask first? A first install (about 3 GB) is always asked."),
        el("div", { class: "row" }, el("span", {}, "Texture updates: "), texNow), el("div", { class: "row" }, texAuto, texAsk));
      break;
    }
    case "preparation": {
      box.append(el("h2", {}, "Preparing"), p("The launcher writes its PenguinScreen2 settings (your BIOS folder, no setup wizard, your controller) and checks them."));
      const b = el("button", { type: "button", class: "primary", id: "continue" }, "Prepare");
      b.addEventListener("click", () => run("m09_prepare", {}, b)); box.append(b);
      break;
    }
    case "completion": {
      box.append(el("h2", {}, "Ready"), facts(s));
      const b = el("button", { type: "button", class: "primary", id: "continue" }, "Finish");
      b.addEventListener("click", () => run("m09_finish", {}, b)); box.append(b);
      break;
    }
    default:
      box.append(p("This step (" + s.stage + ") has no screen here."));
  }
  return box;
}

function facts(s) {
  const dl = el("dl", {});
  const add = (k, v) => { dl.append(el("dt", {}, k), el("dd", {}, v == null ? "not set" : Array.isArray(v) ? (v.length ? v.join(", ") : "none") : String(v))); };
  add("PenguinScreen2", s.emulator); add("Deluxe version", s.deluxe_version); add("Image", s.deluxe_image); add("Stock disc", s.stock_disc);
  add("BIOS folder", s.bios_folder); add("Memory cards copied", s.memory_cards); if (s.cards_note) add("Memory cards", s.cards_note); add("Controller", s.controller); add("Data folder", s.data_root);
  return dl;
}

function draw() {
  const s = state; if (!s) return;
  const ready = s.stage === "ready";
  document.querySelectorAll("#nav button").forEach((b) => { b.disabled = !ready; b.classList.toggle("on", ready && b.dataset.page === page); });
  $("setup").hidden = ready; $("play").hidden = !ready || page !== "play"; $("settings").hidden = !ready || page !== "settings";
  $("mods-page").hidden = !ready || page !== "mods";
  if (!ready) {
    $("title").textContent = "Setting up"; $("step").textContent = "Step " + s.position + " of " + s.total;
    const box = $("setup"); box.replaceChildren(setupScreen(s));
    // Keyboard first: the path box, else the step's main button, has focus,
    // so Enter answers the step.
    const f = $("path") || $("continue"); if (f) f.focus();
    return;
  }
  $("title").textContent = TITLES[page]; $("step").textContent = "";
  if (page === "play" && document.activeElement === document.body) $("play-button").focus();
  $("version").textContent = "Version " + (s.deluxe_version || "?") + " · " + (s.deluxe_image || "");
  // A mod that is turned on but is not in the installed pack is listed too,
  // so it can be seen and turned off; Play skips it.
  const mods = $("mods"); mods.replaceChildren(...s.mods.map((m) => {
    const sw = el("button", { type: "button", class: "switch" + (m.on ? " on" : ""), "aria-pressed": String(m.on), "data-mod": m.name }, m.on ? "On" : "Off");
    sw.addEventListener("click", () => run("m09_set_mod", { name: m.name, on: !m.on }, sw));
    const name = m.missing ? el("span", {}, m.name, " ", el("span", { class: "muted" }, "(not in the installed pack, so it is not applied)")) : el("span", {}, m.name);
    return el("div", { class: "mod" }, name, sw);
  }));
  $("mods-note").textContent = s.mods_note || "";
  // The folders version prunes set aside: read only, each can be opened.
  const kept = s.kept_mods || [];
  $("kept-mods").replaceChildren(...(kept.length ? kept.map((k) => {
    const open = el("button", { type: "button", title: k.path }, "Open folder");
    open.addEventListener("click", () => run("m09_open_kept", { path: k.path }, open));
    const what = k.files + (k.files === 1 ? " file, " : " files, ") + size(k.bytes);
    return el("div", { class: "mod" }, el("span", {}, k.name, " ", el("span", { class: "muted" }, "(" + what + ")")), open);
  }) : [el("p", { class: "muted" }, "None")]));
  $("own-ps2-path").textContent = (s.own_ps2_folder || "not known") + (s.own_ps2_chosen ? " (chosen)" : " (the usual folder)");
  $("own-ps2-usual").hidden = !s.own_ps2_chosen;
  $("own-ps2-move").textContent = s.pack_waiting_note || "";
  $("play-textures-note").textContent = s.pack_waiting_note || "";
  // Another version's textures, offered here.
  // With a downloader that runs in the background the launcher moves the
  // textures by itself (textureAuto), so the offer and its button are not shown.
  $("play-textures-carry").textContent = textureJob.background ? "" : (s.texture_carry_note || "");
  $("texture-carry").hidden = !s.texture_carry_from || textureJob.background;
  // The pack's folder beside the downloader: where it comes from, and a
  // sentence when PenguinScreen2 opened on its own does not look there.
  $("pack-folder-path").textContent = (s.pack_folder || "not known") + " (" + s.pack_folder_from + ")";
  $("texture-updates-now").textContent = s.texture_updates_automatic === false ? "Ask me first" : "Update them by themselves";
  $("graphics-now").textContent = (s.graphics === "performance" ? "Performance" : "Steam Deck") + (s.graphics_chosen ? " (chosen by you)" : " (the launcher's choice until you pick one)");
  $("graphics-about").textContent = s.graphics_about || "";
  $("graphics-kept").textContent = s.graphics_kept || "";
  $("graphics-performance").classList.toggle("primary", s.graphics === "performance");
  $("graphics-deck").classList.toggle("primary", s.graphics !== "performance");
  $("pack-folder-theirs").hidden = !s.pack_folder_chosen;
  $("pack-folder-warn").textContent = s.pack_folder_note || "";
  $("pack-layout-note").textContent = s.pack_layout_note || "";
  // Kept Deluxe versions: the one that plays, and Use for each other.
  $("deluxe-kept").replaceChildren(...(s.deluxe_kept || []).map((k) => {
    const use = el("button", { type: "button", title: k.disc }, k.plays ? "Plays" : "Use");
    use.disabled = k.plays;
    use.addEventListener("click", () => run("m09_use_deluxe", { version: k.version }, use));
    return el("div", { class: "mod" }, el("span", {}, "Deluxe " + k.version), use);
  }));
  $("facts").replaceChildren(...facts(s).childNodes);
  $("downloader").textContent = "Texture downloader" + (s.downloader ? " (" + s.downloader + ")" : "");
}

// A page is drawn at once from what the window holds, then read again: the
// texture downloader runs as its own program, so a pack it installed after
// the window last looked shows up without restarting the launcher.
// What a folder button answered belongs to that press: it is taken away on
// leaving the page, before a later change can make it untrue.
document.querySelectorAll("#nav button").forEach((b) => b.addEventListener("click", () => {
  page = b.dataset.page; clearFolderNotes(); draw(); refresh();
}));

// Cheats: the release's cheat files for this version, each with a switch.
// The list is read from the release (downloaded once) when the player asks.
let cheats = null;
function drawCheats() {
  const box = $("cheats");
  if (!cheats) { box.replaceChildren(); return; }
  const on = cheats.cheats.filter((c) => c.on).map((c) => c.id);
  box.replaceChildren(...cheats.cheats.map((c) => {
    const name = el("span", {}, c.title, c.test ? el("span", { class: "muted" }, " (test)") : "", el("br", {}), el("span", { class: "muted" }, c.about || ""));
    if (c.yours) return el("div", { class: "mod" }, name, el("span", { class: "muted" }, "Your own file, left as it is"));
    const sw = el("button", { type: "button", class: "switch" + (c.on ? " on" : ""), "aria-pressed": String(c.on), "data-cheat": c.id }, c.on ? "On" : "Off");
    sw.addEventListener("click", async () => {
      const want = c.on ? on.filter((x) => x !== c.id) : on.concat([c.id]);
      const r = await run("m09_cheats_apply", { on: want }, sw);
      if (r) await loadCheats(r);
    });
    return el("div", { class: "mod" }, name, sw);
  }));
  if (cheats.off_for_this_game) $("cheats-note").textContent = "Cheats are turned off for this game in PenguinScreen2's own settings, so none of these run until you turn them on there.";
}
// `said`: what a switch just did, kept above the reloaded list.
async function loadCheats(said) {
  const r = await run("m09_cheats", {}, $("cheats-load"));
  if (!r) return;
  cheats = r.cheats ? r : null;
  $("cheats-note").textContent = [said, r.note].filter(Boolean).join(" ");
  drawCheats();
}
$("cheats-load").addEventListener("click", () => loadCheats());
$("play-button").addEventListener("click", async () => {
  const b = $("play-button");
  $("play-result").textContent = (state && state.pack_move_pending)
    ? "Moving the texture pack to " + (state.pack_folder_chosen ? "the folder you chose" : "your PenguinScreen2 folder") + " first (across drives this can take a minute), then the game starts. Close its window to come back here."
    : "The game is running. Close its window to come back here.";
  const r = await run("m09_play", {}, b); $("play-result").textContent = r || "";
  refresh();
});
// The texture downloader's sentence names the folder it was opened on: a
// folder change makes it untrue, so it goes with the folder notes.
function clearFolderNotes() {
  for (const id of ["pack-folder-note", "own-ps2-note", "downloader-note", "graphics-note", "texture-action-note"]) $(id).textContent = "";
}

$("own-ps2-folder").addEventListener("click", async () => {
  const p = await invoke("m09_pick", { kind: "ps2folder" });
  if (!p) return;
  const r = await run("m09_own_ps2_folder", { path: p }, $("own-ps2-folder")); clearFolderNotes(); $("own-ps2-note").textContent = r || ""; refresh();
});
$("own-ps2-usual").addEventListener("click", async () => {
  const r = await run("m09_own_ps2_folder", { path: null }, $("own-ps2-usual")); clearFolderNotes(); $("own-ps2-note").textContent = r || ""; refresh();
});
$("pack-folder").addEventListener("click", async () => {
  const p = await invoke("m09_pick", { kind: "packfolder" });
  if (!p) return;
  const r = await run("m09_pack_folder", { path: p }, $("pack-folder")); clearFolderNotes(); $("pack-folder-note").textContent = r || ""; refresh();
});
$("pack-folder-theirs").addEventListener("click", async () => {
  const r = await run("m09_pack_folder", { path: null }, $("pack-folder-theirs")); clearFolderNotes(); $("pack-folder-note").textContent = r || ""; refresh();
});
for (const [id, preset] of [["graphics-performance", "performance"], ["graphics-deck", "steam-deck"]]) {
  $(id).addEventListener("click", async () => {
    const r = await run("m09_graphics", { preset: preset }, $(id)); $("graphics-note").textContent = r || ""; refresh();
  });
}
$("texture-update").addEventListener("click", async () => {
  const b = $("texture-update"); $("texture-action-note").textContent = "Checking the newest release of the texture downloader…";
  const r = await run("m09_texture_downloader", {}, b); $("texture-action-note").textContent = r || ""; refresh();
});
$("texture-carry").addEventListener("click", async () => {
  const b = $("texture-carry"); $("texture-action-note").textContent = "Moving the textures and opening the texture downloader…";
  const r = await run("m09_texture_carry", {}, b); $("texture-action-note").textContent = r || ""; refresh();
});
$("downloader").addEventListener("click", async () => {
  const b = $("downloader"); $("downloader-note").textContent = "Checking the newest release…";
  const r = await run("m09_texture_downloader", {}, b); $("downloader-note").textContent = r || ""; refresh();
});
document.querySelectorAll("[data-folder]").forEach((b) => b.addEventListener("click", () => run("m09_open_folder", { which: b.dataset.folder })));
$("site").addEventListener("click", (e) => { e.preventDefault(); run("m09_open_site", { url: "https://github.com/maddendeluxe/madden09deluxe" }); });
// The launcher's own update: a check (also once at start, quietly), then a
// button. An offer is also shown in a banner above every page, setup included,
// because Settings cannot be opened until setup is finished. When the player
// chose automatic updates, a new version is applied at start without asking,
// once per version.
function launcherNote(v) {
  if (!v) return "";
  if (v.offer) return "Launcher " + v.newest + " is available (this is " + v.current + ")." + (v.cannot ? " " + v.cannot : "");
  return v.newest ? "The launcher is up to date (" + v.current + ")." : (v.note || "");
}
function launcherSay(text) { $("launcher-note").textContent = text; $("launcher-banner-text").textContent = text; }
async function launcherCheck(quiet) {
  const b = $("launcher-check");
  let v = null;
  if (quiet) { try { v = await invoke("m09_launcher_check", {}); } catch (_) { return; } }
  else { $("launcher-note").textContent = "Checking the launcher's releases…"; v = await run("m09_launcher_check", {}, b); }
  if (!v) { $("launcher-note").textContent = ""; return; }
  const can = v.offer && !v.cannot;
  $("launcher-update").hidden = !can;
  $("launcher-banner").hidden = !v.offer; $("launcher-banner-update").hidden = !can;
  $("launcher-banner-text").textContent = v.offer ? launcherNote(v) : "";
  if (quiet && !v.offer) return;
  $("launcher-note").textContent = launcherNote(v);
  if (quiet && v.auto) launcherUpdate(true, $("launcher-banner-update"));
}
async function launcherUpdate(automatic, button) {
  launcherSay("Downloading and checking the new launcher…");
  const r = await run("m09_launcher_update", { automatic }, button);
  launcherSay(r || "Not updated. The reason is shown below.");
}
$("launcher-check").addEventListener("click", () => launcherCheck(false));
$("launcher-update").addEventListener("click", () => launcherUpdate(false, $("launcher-update")));
$("launcher-banner-update").addEventListener("click", () => launcherUpdate(false, $("launcher-banner-update")));
launcherCheck(true);
// PenguinScreen2 updates: a check, then a button; kept versions each with Use.
async function ps2Check() {
  const b = $("ps2-check"); $("ps2-note").textContent = "Checking PenguinScreen2's releases…";
  const v = await run("m09_ps2_check", {}, b); if (!v) { $("ps2-note").textContent = ""; return; }
  $("ps2-note").textContent = v.offer ? "PenguinScreen2 " + v.newest + " is available." : v.newest ? "No newer PenguinScreen2 (newest " + v.newest + ")." : (v.note || "");
  $("ps2-install").hidden = !v.offer;
  $("ps2-kept").replaceChildren(...v.kept.map((k) => {
    const use = el("button", { type: "button", title: k.program }, k.plays ? "Plays" : "Use");
    use.disabled = k.plays;
    use.addEventListener("click", async () => { if (await run("m09_ps2_use", { version: k.version }, use)) ps2Check(); });
    return el("div", { class: "mod" }, el("span", {}, "PenguinScreen2 " + k.version), use);
  }));
}
$("ps2-check").addEventListener("click", ps2Check);
$("ps2-install").addEventListener("click", async () => {
  const b = $("ps2-install"); $("ps2-note").textContent = "Downloading and checking…";
  const r = await run("m09_ps2_install", {}, b); if (r) { await ps2Check(); $("ps2-note").textContent = r; } else { $("ps2-note").textContent = "Not installed. The reason is shown below."; }
});
$("deluxe-update").addEventListener("click", async () => {
  const b = $("deluxe-update"); $("deluxe-note").textContent = "Building… this can take a few minutes.";
  const r = await run("m09_deluxe_update", {}, b); $("deluxe-note").textContent = r || ""; refresh();
});
// The roster card again, for when setup's install did not happen (a download
// that failed, a slot question answered No).
$("roster-card").addEventListener("click", async () => {
  const b = $("roster-card"); $("roster-note").textContent = "Installing the release's roster card…";
  const r = await run("m09_roster_card", {}, b); $("roster-note").textContent = typeof r === "string" ? r : "Not installed. The reason is shown below.";
});
async function refresh() { await run("m09_state", {}, null, true); textureCheck(); }

// Whether the textures need or have an update. The
// launcher asks GitHub at most every 30 minutes; a failed check is said quietly
// in Settings and never shown as an error.
async function textureCheck() {
  let v;
  try { v = await invoke("m09_texture_check", {}); } catch (_) { return; }
  const say = v.below_minimum || v.update || "";
  $("play-textures-update").textContent = textureJob.background ? "" : say;
  $("texture-status").textContent = say || v.note || "";
  $("texture-update").hidden = !say || textureJob.background;
  textureAuto(false);
}

// Texture jobs in the background (m09_texture_auto): when the installed
// texture downloader runs with no window, the launcher installs, moves and
// updates the playing version's textures by itself while nothing plays, and
// shows how far it is here, with Stop; Update textures and Move textures here
// are then not shown. A failed job is said here, with Try again.
let textureJob = { background: false };
let jobRound = 0;
// "Not now" on the first-install offer: not asked again until the launcher opens again.
let textureLater = false;
const OFFER_BUTTON = { install: "Install textures", update: "Update textures", move: "Move textures here" };
function drawJob(j) {
  textureJob = j || { background: false };
  const offered = Boolean(textureJob.offer) && !textureJob.running && !(textureJob.offer_kind === "install" && textureLater);
  $("texture-job").textContent = offered ? textureJob.offer : (textureJob.sentence || "");
  $("texture-job-go").hidden = !offered;
  if (offered) $("texture-job-go").textContent = OFFER_BUTTON[textureJob.offer_kind] || "Start";
  $("texture-job-later").hidden = !(offered && textureJob.offer_kind === "install");
  $("texture-job-stop").hidden = !textureJob.running;
  $("texture-job-retry").hidden = !textureJob.retry || offered;
  if (textureJob.background) {
    $("texture-update").hidden = true; $("texture-carry").hidden = true;
    $("play-textures-update").textContent = ""; $("play-textures-carry").textContent = "";
  }
  const round = ++jobRound;
  if (textureJob.running) setTimeout(() => { if (round === jobRound) pollJob(); }, 1500);
}
async function pollJob() {
  let j;
  try { j = await invoke("m09_texture_job", {}); } catch (_) { return; }
  const was = textureJob.running; drawJob(j);
  // A job that just ended changed the pack: draw the page and check again.
  if (was && !j.running) refresh();
}
async function textureAuto(force) {
  let j;
  try { j = await invoke("m09_texture_auto", { force: !!force }); } catch (e) { if (force) showError(e); return; }
  drawJob(j);
}
$("texture-job-stop").addEventListener("click", async () => {
  const b = $("texture-job-stop");
  const j = await run("m09_texture_job_stop", {}, b); if (j) drawJob(j);
});
$("texture-job-retry").addEventListener("click", () => textureAuto(true));
$("texture-job-go").addEventListener("click", () => textureAuto(true));
$("texture-job-later").addEventListener("click", () => {
  textureLater = true;
  drawJob(textureJob);
  $("texture-job").textContent = "You can play without textures. The launcher asks again the next time it opens.";
});
async function textureUpdatesChoose(automatic, b) {
  const r = await run("m09_texture_updates", { automatic }, b);
  if (r !== null) $("texture-updates-now").textContent = r ? "Update them by themselves" : "Ask me first";
}
$("texture-updates-auto").addEventListener("click", () => textureUpdatesChoose(true, $("texture-updates-auto")));
$("texture-updates-ask").addEventListener("click", () => textureUpdatesChoose(false, $("texture-updates-ask")));
refresh();
