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

function renderPeers() {
  const list = $("devices");
  list.replaceChildren();
  for (const peer of state.peers) {
    const always = el("input", { type: "checkbox" });
    always.checked = !!peer.autoAccept;
    always.addEventListener("change", async () => {
      await invoke("set_auto_accept", { peer: peer.id, value: always.checked });
      peer.autoAccept = always.checked;
    });
    list.append(
      el("li", {},
        el("div", {},
          el("div", { class: "name" }, peer.name),
          el("div", { class: "mono muted small" }, peer.fingerprint),
          el("label", { class: "small muted always" }, always, "Always allow files")),
        el("button", { class: "small", title: "Remove this device", onclick: () => forget(peer) }, "Forget")));
  }
  $("no-devices").classList.toggle("hidden", state.peers.length > 0);

  const select = $("target");
  select.replaceChildren(...state.peers.map((p) => el("option", { value: p.id }, p.name)));
  if (!state.peers.some((p) => p.id === state.target)) state.target = state.peers[0]?.id ?? null;
  if (state.target) select.value = state.target;
  invoke("set_target", { peer: state.target });

  const ready = state.peers.length > 0;
  $("send-text").disabled = !ready;
  $("send-clipboard").disabled = !ready;
  $("target").disabled = !ready;
  $("dropzone").classList.toggle("disabled", !ready);
  if (!ready) setStatus("Pair a phone to start sending.");
  else if ($("send-status").dataset.kind === "hint") setStatus("");
}

function setStatus(text, kind = "hint") {
  $("send-status").textContent = text;
  $("send-status").dataset.kind = kind;
}

async function forget(peer) {
  if (!confirm(`Forget ${peer.name}? It will need to pair again.`)) return;
  await invoke("forget_peer", { peer: peer.id });
  await refresh();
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
    const tick = () => {
      const left = Math.max(0, offer.expires - Math.floor(Date.now() / 1000));
      $("countdown").textContent = left;
      if (left === 0) {
        clearInterval(state.countdown);
        if (state.pairingId == null && dialog.open) startPairing();
      }
    };
    tick();
    state.countdown = setInterval(tick, 1000);
  } catch (e) {
    alert(`Could not create a pairing code: ${e}`);
  }
}

function endPairing() {
  clearInterval(state.countdown);
  state.pairingId = null;
  invoke("cancel_offer");
  if (dialog.open) dialog.close();
}

$("pair-button").addEventListener("click", startPairing);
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
  $("sas").textContent = `${ev.sas.slice(0, 3)} ${ev.sas.slice(3)}`;
  $("sas-yes").disabled = $("sas-no").disabled = false;
  $("sas-wait")?.remove();
  showPairView("pair-code-view");
  if (!dialog.open) dialog.showModal();
  window.focus();
}

function onPairingResult(ok, text) {
  state.pairingId = null;
  $("sas-wait")?.remove();
  $("pair-result-title").textContent = ok ? "Paired" : "Pairing failed";
  $("pair-result-text").textContent = text;
  showPairView("pair-result-view");
  if (!dialog.open) dialog.showModal();
}

// ---------------------------------------------------------------- portal effects

const prefersReducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

/** A chip with `label` flies from `from` (element or point) into the portal. */
function suckIn(label, from) {
  const portal = $("portal");
  if (prefersReducedMotion || !portal) return;
  const p = portal.getBoundingClientRect();
  const start = from instanceof Element ? from.getBoundingClientRect() : from;
  const chip = el("div", { class: "fly" }, label);
  document.body.append(chip);
  const sx = (start.left ?? start.x) + (start.width ?? 0) / 2;
  const sy = (start.top ?? start.y) + (start.height ?? 0) / 2;
  chip.style.left = `${sx}px`;
  chip.style.top = `${sy}px`;
  chip.style.transform = "translate(-50%, -50%)";
  requestAnimationFrame(() => requestAnimationFrame(() => {
    const dx = p.left + p.width / 2 - sx;
    const dy = p.top + p.height / 2 - sy;
    chip.style.transform = `translate(calc(-50% + ${dx}px), calc(-50% + ${dy}px)) scale(0.1) rotate(540deg)`;
    chip.style.opacity = "0";
    chip.style.filter = "blur(3px)";
  }));
  setTimeout(() => chip.remove(), 700);
  pulse();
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
  state.target = e.target.value;
  invoke("set_target", { peer: state.target });
});

$("compose").addEventListener("submit", async (e) => {
  e.preventDefault();
  const text = $("text").value;
  if (!text.trim() || !state.target) return;
  $("send-text").disabled = true;
  setStatus("Sending…", "info");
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
    $("send-text").disabled = state.peers.length === 0;
  }
});

async function sendClipboard() {
  if (!state.target) {
    setStatus("Pair a phone first.", "error");
    return;
  }
  $("send-clipboard").disabled = true;
  setStatus("Sending your clipboard…", "info");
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
    $("send-clipboard").disabled = state.peers.length === 0;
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
  $("feed").prepend(item);
  $("feed-empty").classList.add("hidden");
  while ($("feed").children.length > 100) $("feed").lastChild.remove();
}

function meta(left) {
  return el("div", { class: "meta" }, el("span", {}, left), el("span", {}, time()));
}

function onText(ev) {
  pulse();
  addFeed(el("li", {},
    meta(`Text from ${ev.peer.name}`),
    el("div", { class: "body" }, ev.text),
    el("div", { class: "row" },
      el("button", { class: "small", onclick: () => navigator.clipboard.writeText(ev.text) }, "Copy"))));
}

function onUrl(ev) {
  pulse();
  addFeed(el("li", {},
    meta(`Link from ${ev.peer.name}`),
    el("div", { class: "body mono small" }, ev.url),
    el("div", { class: "row" },
      el("button", { class: "small primary", onclick: () => invoke("open_url", { url: ev.url }) }, "Open in browser"),
      el("button", { class: "small", onclick: () => navigator.clipboard.writeText(ev.url) }, "Copy"))));
}

function onTransferStarted(ev) {
  const bar = el("progress", { max: "1", value: "0" });
  const label = el("span", { class: "small muted" },
    ev.incoming ? `0 of ${formatBytes(ev.total)}` : `Waiting for ${ev.peer.name} to accept…`);
  const item = el("li", {},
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
  t.label.textContent = `${formatBytes(ev.done)} of ${formatBytes(ev.total)}`;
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
    addFeed(el("li", {}, meta("Transfer failed"), el("div", { class: "fail" }, ev.reason)));
    return;
  }
  t.bar.remove();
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
