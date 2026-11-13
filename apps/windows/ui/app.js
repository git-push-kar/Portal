// Portal for Windows UI. All peer-supplied strings are inserted with
// textContent; only the locally generated QR SVG is inserted as markup.
"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
const state = { peers: [], target: null, pairingId: null, countdown: null, transfers: new Map() };

function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") node.className = v;
    else if (k.startsWith("on")) node.addEventListener(k.slice(2), v);
    else node.setAttribute(k, v);
  }
  for (const child of children) {
    if (child == null) continue;
    node.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
  return node;
}

function formatBytes(n) {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let i = -1;
  do { n /= 1024; i++; } while (n >= 1024 && i < units.length - 1);
  return `${n.toFixed(n < 10 ? 1 : 0)} ${units[i]}`;
}

function time() {
  return new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

// ---------------------------------------------------------------- status

async function refresh() {
  const s = await invoke("status");
  $("device-name").textContent = s.name;
  $("fingerprint").textContent = s.fingerprint;
  $("listen-info").textContent = `Listening on port ${s.port}`;
  state.peers = s.peers;
  renderPeers();
}

function selectTarget(id) {
  state.target = id;
  renderPeers();
}

function renderPeers() {
  if (!state.peers.some((p) => p.id === state.target)) state.target = state.peers[0]?.id ?? null;
  const many = state.peers.length > 1;

  const list = $("devices");
  list.replaceChildren();
  for (const peer of state.peers) {
    const selected = peer.id === state.target;
    const always = el("input", { type: "checkbox" });
    always.checked = !!peer.autoAccept;
    always.addEventListener("change", async () => {
      await invoke("set_auto_accept", { peer: peer.id, value: always.checked });
      peer.autoAccept = always.checked;
    });
    // The card picks where things are sent; the fingerprint stays on hover.
    const pick = el("button", {
      class: "pick", type: "button", title: `Fingerprint ${peer.fingerprint}`,
      "aria-pressed": String(selected), onclick: () => selectTarget(peer.id),
    },
      el("span", { class: "avatar", "aria-hidden": "true" }),
      el("div", { class: "info" },
        el("div", { class: "name" }, peer.name),
        selected
          ? el("div", { class: "sub small" }, "Sending here")
          : el("div", { class: "sub muted small" }, "Click to send here")));
    list.append(
      el("li", { class: selected ? "selected" : "" },
        pick,
        forgetButton(peer),
        el("label", { class: "small muted always" }, "Always allow files", always)));
  }
  $("no-devices").classList.toggle("hidden", state.peers.length > 0);

  // One device needs no picker: just say where things go.
  const select = $("target");
  select.replaceChildren(...state.peers.map((p) => el("option", { value: p.id }, p.name)));
  if (state.target) select.value = state.target;
  select.classList.toggle("hidden", !many);
  $("target-name").textContent = many ? "" : state.target ? peerName(state.target) : "no device yet";
  $("target-name").classList.toggle("hidden", many);
  invoke("set_target", { peer: state.target });

  const ready = state.peers.length > 0;
  $("dropzone").classList.toggle("disabled", !ready);
  $("drop-headline").textContent = ready ? "Drop files or folders into the portal" : "Pair a phone to open the portal";
  $("drop-hint").textContent = ready
    ? "Anywhere on this window works. Or drag anything to the top of your screen — a portal opens there too."
    : "Scan one code with the Portal app on your phone, then send files, text, and links both ways.";
  $("pair-cta").classList.toggle("hidden", ready);
  updateSendButtons();
}

function updateSendButtons() {
  const ready = state.peers.length > 0;
  $("send-text").disabled = !ready || state.sendingText || !$("text").value.trim();
  $("send-clipboard").disabled = !ready || state.sendingClipboard;
}

/** "Forget" asks once more in place: a second click within 3 s removes. */
function forgetButton(peer) {
  let armed = null;
  const button = el("button", { class: "small quiet", type: "button", title: "Remove this device" }, "Forget");
  const disarm = () => {
    clearTimeout(armed);
    armed = null;
    button.textContent = "Forget";
    button.title = "Remove this device";
    button.classList.remove("confirm");
  };
  button.addEventListener("click", async () => {
    if (armed == null) {
      button.textContent = "Forget?";
      button.title = `Click again to remove ${peer.name}. It will need to pair again.`;
      button.classList.add("confirm");
      armed = setTimeout(disarm, 3000);
      return;
    }
    disarm();
    try {
      await invoke("forget_peer", { peer: peer.id });
      setStatus(`${peer.name} was removed.`, "info");
    } catch (e) {
      setStatus(`Could not remove ${peer.name}: ${e}`, "error");
    }
    await refresh();
  });
  button.addEventListener("blur", disarm);
  return button;
}

let statusTimer = null;

function setStatus(text, kind = "hint") {
  const status = $("send-status");
  status.textContent = text;
  status.dataset.kind = kind;
  status.classList.remove("changed");
  void status.offsetWidth;
  if (text) status.classList.add("changed");
  // Good news fades by itself; errors stay until the next action.
  clearTimeout(statusTimer);
  if (text && kind === "info") statusTimer = setTimeout(() => setStatus(""), 6000);
}

/** Copies `text` and confirms on the button that was pressed. */
async function copyWith(button, text) {
  const label = button.textContent;
  try {
    await navigator.clipboard.writeText(text);
    button.textContent = "Copied";
    button.classList.add("done");
  } catch {
    button.textContent = "Could not copy";
  }
  setTimeout(() => {
    button.textContent = label;
    button.classList.remove("done");
  }, 1400);
}

function peerName(id) {
  return state.peers.find((p) => p.id === id)?.name ?? "device";
}

// ---------------------------------------------------------------- pairing

const dialog = $("pair-dialog");

function showPairView(view) {
  for (const id of ["pair-qr-view", "pair-code-view", "pair-result-view"]) {
    $(id).classList.toggle("hidden", id !== view);
  }
}

async function startPairing() {
  try {
    const offer = await invoke("create_offer");
    $("qr").innerHTML = offer.svg; // generated locally by the qrcode crate
    $("qr-text").value = offer.text;
    showPairView("pair-qr-view");
    dialog.showModal();
    clearInterval(state.countdown);
    const total = Math.max(1, offer.expires - Math.floor(Date.now() / 1000));
    const tick = () => {
      const left = Math.max(0, offer.expires - Math.floor(Date.now() / 1000));
      $("countdown").textContent = left;
      // The bar is one second ahead: it glides to where the number will be.
      $("countdown-bar").style.transform = `scaleX(${Math.max(0, left - 1) / total})`;
      if (left === 0) {
        clearInterval(state.countdown);
        if (state.pairingId == null && dialog.open) startPairing();
      }
    };
    tick();
    state.countdown = setInterval(tick, 1000);
  } catch (e) {
    setStatus(`Could not create a pairing code: ${e}`, "error");
  }
}

function endPairing() {
  clearInterval(state.countdown);
  state.pairingId = null;
  invoke("cancel_offer");
  if (dialog.open) dialog.close();
}

$("pair-button").addEventListener("click", startPairing);
$("pair-cta").addEventListener("click", startPairing);
$("pair-cancel").addEventListener("click", endPairing);
$("pair-done").addEventListener("click", endPairing);
dialog.addEventListener("cancel", (e) => {
  e.preventDefault();
  if (state.pairingId != null) invoke("confirm_pairing", { pairingId: state.pairingId, accept: false });
  endPairing();
});

$("sas-yes").addEventListener("click", () => {
  invoke("confirm_pairing", { pairingId: state.pairingId, accept: true });
  $("sas-yes").disabled = $("sas-no").disabled = true;
  $("sas").after(Object.assign(el("p", { class: "muted small", id: "sas-wait" }), { textContent: "Waiting for your phone…" }));
});
$("sas-no").addEventListener("click", () => {
  invoke("confirm_pairing", { pairingId: state.pairingId, accept: false });
});

function onPairingCode(ev) {
  state.pairingId = ev.pairingId;
  clearInterval(state.countdown);
  $("sas").setAttribute("aria-label", `${ev.sas.slice(0, 3)} ${ev.sas.slice(3)}`);
  $("sas").replaceChildren(...[...ev.sas].map((digit, i) => {
    const tile = el("span", { "aria-hidden": "true" }, digit);
    tile.style.setProperty("--i", i);
    return tile;
  }));
  $("sas-yes").disabled = $("sas-no").disabled = false;
  $("sas-wait")?.remove();
  showPairView("pair-code-view");
  if (!dialog.open) dialog.showModal();
  window.focus();
}

function onPairingResult(ok, text) {
  state.pairingId = null;
  $("sas-wait")?.remove();
  $("pair-result-mark").classList.toggle("fail", !ok);
  $("pair-result-title").textContent = ok ? "Paired" : "Pairing failed";
  $("pair-result-text").textContent = text;
  showPairView("pair-result-view");
  if (!dialog.open) dialog.showModal();
}

// ---------------------------------------------------------------- portal effects

const prefersReducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

/** A chip with `label` arcs from `from` (element or point) into the portal. */
function suckIn(label, from) {
  const portal = $("portal");
  if (prefersReducedMotion || !portal) return;
  const p = portal.getBoundingClientRect();
  const start = from instanceof Element ? from.getBoundingClientRect() : from;
  const chip = el("div", { class: "fly" }, label);
  document.body.append(chip);
  const sx = (start.left ?? start.x) + (start.width ?? 0) / 2;
  const sy = (start.top ?? start.y) + (start.height ?? 0) / 2;
  const ex = p.left + p.width / 2;
  const ey = p.top + p.height / 2;
  // One straight, decelerating glide that thins out as it reaches the lens.
  const at = (x, y, extra = "") => `translate(${x}px, ${y}px) translate(-50%, -50%) ${extra}`;
  const flight = chip.animate([
    { transform: at(sx, sy, "scale(0.96)"), opacity: 0 },
    { transform: at(sx + (ex - sx) * 0.08, sy + (ey - sy) * 0.08), opacity: 1, offset: 0.18 },
    { transform: at(sx + (ex - sx) * 0.8, sy + (ey - sy) * 0.8, "scale(0.7)"), opacity: 0.85, offset: 0.72 },
    { transform: at(ex, ey, "scale(0.3)"), opacity: 0 },
  ], { duration: 560, easing: "cubic-bezier(0.45, 0, 0.2, 1)", fill: "forwards" });
  flight.onfinish = () => { chip.remove(); pulse(); };
  flight.oncancel = () => chip.remove();
}

function pulse() {
  const portal = $("portal");
  if (!portal) return;
  portal.classList.remove("pulse");
  void portal.offsetWidth;
  portal.classList.add("pulse");
}

function busy(on) {
  $("portal")?.classList.toggle("busy", on);
}

// ---------------------------------------------------------------- sending

$("target").addEventListener("change", (e) => {
  selectTarget(e.target.value);
});

$("compose").addEventListener("submit", async (e) => {
  e.preventDefault();
  const text = $("text").value;
  if (!text.trim() || !state.target) return;
  state.sendingText = true;
  updateSendButtons();
  setStatus("Sending…");
  suckIn(text.length > 40 ? `${text.slice(0, 40)}…` : text, $("text"));
  busy(true);
  try {
    await invoke("send_text", { peer: state.target, text });
    $("text").value = "";
    setStatus(`Sent to ${peerName(state.target)}.`, "info");
  } catch (err) {
    setStatus(`Could not send: ${err}`, "error");
  } finally {
    busy(false);
    state.sendingText = false;
    updateSendButtons();
  }
});

async function sendClipboard() {
  if (!state.target) {
    setStatus("Pair a phone first.", "error");
    return;
  }
  state.sendingClipboard = true;
  updateSendButtons();
  setStatus("Sending your clipboard…");
  busy(true);
  try {
    const sent = await invoke("send_clipboard", { peer: state.target });
    sent.names.slice(0, 4).forEach((n, i) => setTimeout(() => suckIn(n ?? "clipboard", $("send-clipboard")), i * 120));
    const what = sent.kind === "text" ? "Text" : sent.kind === "image" ? "Image" : `${sent.names.length} file(s)`;
    setStatus(`${what} from your clipboard sent to ${peerName(state.target)}.`, "info");
  } catch (err) {
    setStatus(`Could not send the clipboard: ${err}`, "error");
  } finally {
    busy(false);
    state.sendingClipboard = false;
    updateSendButtons();
  }
}

$("send-clipboard").addEventListener("click", sendClipboard);

// Ctrl+V anywhere outside the text box sends the clipboard. Inside the box,
// pasting an image (which a text box cannot hold) sends it too.
document.addEventListener("keydown", (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "v" && document.activeElement !== $("text")) {
    e.preventDefault();
    sendClipboard();
  }
});
$("text").addEventListener("paste", (e) => {
  const items = [...(e.clipboardData?.items ?? [])];
  if (items.some((i) => i.kind === "file")) {
    e.preventDefault();
    sendClipboard();
  }
});

$("text").addEventListener("input", updateSendButtons);
$("text").addEventListener("keydown", (e) => {
  if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) $("compose").requestSubmit();
});

async function sendPaths(paths) {
  if (!state.target) {
    setStatus("Pair a phone before dropping files.", "error");
    return;
  }
  const names = paths.map((p) => p.split(/[\\/]/).pop());
  const drop = state.lastDrop ?? { x: window.innerWidth / 2, y: window.innerHeight / 2 };
  names.slice(0, 4).forEach((name, i) => setTimeout(() => suckIn(name, drop), i * 120));
  try {
    await invoke("send_paths", { peer: state.target, paths });
  } catch (err) {
    setStatus(`Could not send: ${err}`, "error");
  }
}

// ---------------------------------------------------------------- activity feed

function addFeed(item) {
  const feed = $("feed");
  const first = feed.firstElementChild;
  const before = first?.getBoundingClientRect().top;
  item.classList.add("new");
  feed.prepend(item);
  $("feed-empty").classList.add("hidden");
  $("feed-clear").classList.remove("hidden");
  while (feed.children.length > 100) feed.lastChild.remove();
  // Older items slide down to make room instead of jumping.
  if (first && !prefersReducedMotion && !document.documentElement.classList.contains("asleep")) {
    const shift = before - first.getBoundingClientRect().top;
    for (const child of [...feed.children].slice(1, 12)) {
      child.animate([{ transform: `translateY(${shift}px)` }, { transform: "none" }],
        { duration: 420, easing: "cubic-bezier(0.22, 1, 0.36, 1)" });
    }
  }
}

// Clears finished items; transfers still running stay.
$("feed-clear").addEventListener("click", () => {
  const running = new Set([...state.transfers.values()].filter((t) => t.bar.isConnected).map((t) => t.item));
  for (const item of [...$("feed").children]) if (!running.has(item)) item.remove();
  const empty = $("feed").children.length === 0;
  $("feed-empty").classList.toggle("hidden", !empty);
  $("feed-clear").classList.toggle("hidden", empty);
});

function meta(left) {
  return el("div", { class: "meta" }, el("span", {}, left), el("span", {}, time()));
}

function onText(ev) {
  pulse();
  addFeed(el("li", { class: "text" },
    meta(`Text from ${ev.peer.name}`),
    el("div", { class: "body" }, ev.text),
    el("div", { class: "row" },
      el("button", { class: "small", onclick: (e) => copyWith(e.currentTarget, ev.text) }, "Copy"))));
}

function onUrl(ev) {
  pulse();
  addFeed(el("li", { class: "link" },
    meta(`Link from ${ev.peer.name}`),
    el("div", { class: "body mono small" }, ev.url),
    el("div", { class: "row" },
      el("button", { class: "small primary", onclick: () => invoke("open_url", { url: ev.url }) }, "Open in browser"),
      el("button", { class: "small", onclick: (e) => copyWith(e.currentTarget, ev.url) }, "Copy"))));
}

function onTransferStarted(ev) {
  const bar = el("progress", { max: "1", value: "0" });
  const label = el("span", { class: "small muted" },
    ev.incoming ? `0 of ${formatBytes(ev.total)}` : `Waiting for ${ev.peer.name} to accept…`);
  const item = el("li", { class: ev.incoming ? "in" : "out" },
    meta(`${ev.incoming ? "Receiving" : "Sending"} ${ev.items} item(s) ${ev.incoming ? "from" : "to"} ${ev.peer.name}`),
    bar, label);
  state.transfers.set(ev.transferId, { item, bar, label, total: ev.total });
  busy(true);
  addFeed(item);
}

function onProgress(ev) {
  const t = state.transfers.get(ev.transferId);
  if (!t) return;
  t.bar.max = Math.max(ev.total, 1);
  t.bar.value = ev.done;
  const percent = Math.floor((ev.done / Math.max(ev.total, 1)) * 100);
  t.label.textContent = `${formatBytes(ev.done)} of ${formatBytes(ev.total)} · ${percent}%`;
}

function onTransferCompleted(ev) {
  const t = state.transfers.get(ev.transferId);
  busy(false);
  pulse();
  if (!t) return;
  t.bar.remove();
  if (!ev.incoming) {
    t.label.replaceWith(el("span", { class: "small ok" }, `Sent ${formatBytes(t.total)}`));
    return;
  }
  const files = el("div", {});
  for (const f of ev.items) {
    files.append(el("div", { class: "file" },
      el("div", {},
        el("div", {}, f.name),
        el("div", { class: "small muted" }, formatBytes(f.size)),
        f.risky ? el("div", { class: "warn" }, "Potentially unsafe file type. Portal will not open it.") : null),
      el("button", { class: "small", onclick: () => invoke("reveal", { path: f.path }) }, "Show in folder")));
  }
  t.label.replaceWith(files);
}

function onTransferFailed(ev) {
  busy(false);
  const t = state.transfers.get(ev.transferId);
  if (!t) {
    addFeed(el("li", { class: "failed" }, meta("Transfer failed"), el("div", { class: "fail" }, ev.reason)));
    return;
  }
  t.bar.remove();
  t.item.classList.remove("in", "out");
  t.item.classList.add("failed");
  t.label.replaceWith(el("span", { class: "small fail" }, `Failed: ${ev.reason}`));
}

// ---------------------------------------------------------------- events

listen("portal", async ({ payload: ev }) => {
  switch (ev.type) {
    case "pairingCode": return onPairingCode(ev);
    case "paired":
      await refresh();
      return onPairingResult(true, `Paired with ${ev.peer.name}. You can now drop files here to send them.`);
    case "pairingFailed": return onPairingResult(false, ev.reason);
    case "text": return onText(ev);
    case "url": return onUrl(ev);
    case "transferStarted": return onTransferStarted(ev);
    case "progress": return onProgress(ev);
    case "transferCompleted": return onTransferCompleted(ev);
    case "transferFailed": return onTransferFailed(ev);
  }
});

listen("portal-drag", ({ payload: ev }) => {
  const overlay = $("drop-overlay");
  if (ev.type === "enter") {
    $("drop-target").textContent = state.target ? peerName(state.target) : "— pair a phone first";
    overlay.classList.remove("hidden");
  } else {
    overlay.classList.add("hidden");
  }
  if (ev.position) state.lastDrop = { x: ev.position.x, y: ev.position.y };
  if (ev.type === "drop" && ev.paths.length) sendPaths(ev.paths);
});

$("open-downloads").addEventListener("click", () => invoke("open_downloads"));

// ---------------------------------------------------------------- appearance

const THEMES = [
  { id: "indigo", name: "Indigo dawn" },
  { id: "teal", name: "Aurora teal" },
  { id: "ember", name: "Ember" },
  { id: "orchid", name: "Orchid dusk" },
  { id: "mono", name: "Mono glass" },
  { id: "ocean", name: "Deep ocean" },
];
const appearance = { theme: "indigo", gate: "portal", edge: "top" };

function applyAppearance(value) {
  Object.assign(appearance, value);
  document.documentElement.dataset.theme = appearance.theme;
  try { localStorage.setItem("portal-theme", appearance.theme); } catch {}
  for (const input of document.querySelectorAll("#appearance-dialog input[type=radio]")) {
    input.checked = input.value === appearance[input.name];
  }
}

// Each swatch carries its own data-theme, so it shows that theme's portal.
$("themes").replaceChildren(...THEMES.map((t) =>
  el("label", { class: "theme-option", "data-theme": t.id },
    el("input", { class: "visually-hidden", type: "radio", name: "theme", value: t.id }),
    el("span", { class: "portal mini", "aria-hidden": "true" }, el("i", { class: "aurora" }), el("i", { class: "rim" })),
    t.name)));

async function chooseAppearance(change) {
  const before = { ...appearance };
  applyAppearance(change);
  try {
    applyAppearance(await invoke("set_appearance", { theme: appearance.theme, gate: appearance.gate, edge: appearance.edge }));
    $("appearance-status").textContent = "";
  } catch (e) {
    applyAppearance(before);
    $("appearance-status").dataset.kind = "error";
    $("appearance-status").textContent = `Could not save: ${e}`;
  }
}

$("appearance-dialog").addEventListener("change", (e) => {
  if (e.target.type === "radio") chooseAppearance({ [e.target.name]: e.target.value });
});
$("open-appearance").addEventListener("click", () => {
  applyAppearance({});
  $("appearance-dialog").showModal();
  // Start on the chosen theme rather than the first swatch.
  document.querySelector("#themes input:checked")?.focus();
});
$("appearance-done").addEventListener("click", () => $("appearance-dialog").close());
$("preview-gate").addEventListener("click", () => invoke("preview_gate"));
listen("appearance", ({ payload }) => applyAppearance(payload));
try {
  const cached = localStorage.getItem("portal-theme");
  if (cached) document.documentElement.dataset.theme = cached;
} catch {}
invoke("get_appearance").then(applyAppearance, () => {});
listen("tray-pair", () => startPairing());

// Pause every animation while the window is hidden in the tray or
// minimized: a hidden page would otherwise keep drawing frames nobody sees.
function setAwake(awake) {
  document.documentElement.classList.toggle("asleep", !awake);
}
listen("portal-visibility", ({ payload }) => setAwake(payload === true));
document.addEventListener("visibilitychange", () => {
  if (document.hidden) setAwake(false);
  else invoke("main_visible").then(setAwake, () => setAwake(true));
});
invoke("main_visible").then(setAwake, () => setAwake(true));

refresh().catch((e) => setStatus(`Portal could not start: ${e}`, "error"));
