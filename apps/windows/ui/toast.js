// Portal pop-up notifications. One window holds a stack of cards; the backend
// sizes the window to the stack and hides it when empty. All peer-supplied
// strings are inserted as text.
"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const stack = document.getElementById("stack");
const cards = new Map(); // key -> { el, timer }
const LIFETIME = 12000;

function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") node.className = v;
    else if (k.startsWith("on")) node.addEventListener(k.slice(2), v);
    else node.setAttribute(k, v);
  }
  for (const c of children) if (c != null) node.append(c instanceof Node ? c : document.createTextNode(String(c)));
  return node;
}

function formatBytes(n) {
  if (n < 1024) return `${n} B`;
  const u = ["KB", "MB", "GB", "TB"];
  let i = -1;
  do { n /= 1024; i++; } while (n >= 1024 && i < u.length - 1);
  return `${n.toFixed(n < 10 ? 1 : 0)} ${u[i]}`;
}

// Sizes and shows the window for the current stack. A microtask, not
// requestAnimationFrame: the window is hidden while empty, and a hidden
// WebView2 can hold animation frames (and throttle timers), which left new
// cards waiting until the next one arrived. getBoundingClientRect() forces
// layout, so the measurement is current either way.
let fitPending = false;
function fit() {
  if (fitPending) return;
  fitPending = true;
  queueMicrotask(() => {
    fitPending = false;
    const h = Math.ceil(stack.getBoundingClientRect().height);
    if (cards.size === 0) invoke("toast_hide");
    else invoke("toast_resize", { height: h });
  });
}

function remove(key) {
  const card = cards.get(key);
  if (!card) return;
  clearTimeout(card.timer);
  cards.delete(key);
  card.el.classList.add("leaving");
  setTimeout(() => { card.el.remove(); fit(); }, 260);
}

function schedule(key, ms = LIFETIME) {
  const card = cards.get(key);
  if (!card) return;
  clearTimeout(card.timer);
  if (ms > 0) card.timer = setTimeout(() => remove(key), ms);
}

function show(key, children, { sticky = false, kind = "" } = {}) {
  const existing = cards.get(key);
  const li = el("li", { class: `toast ${kind}` }, el("div", { class: "ring", "aria-hidden": "true" }), ...children);
  li.addEventListener("mouseenter", () => schedule(key, 0));
  li.addEventListener("mouseleave", () => { if (!sticky) schedule(key); });
  if (existing) {
    clearTimeout(existing.timer);
    existing.el.replaceWith(li);
  } else {
    stack.prepend(li);
  }
  cards.set(key, { el: li, timer: null });
  if (!sticky) schedule(key);
  while (cards.size > 4) remove([...cards.keys()][0]);
  fit();
  return li;
}

function header(title, from, key) {
  return [
    el("div", { class: "title" }, el("span", {}, title),
      el("button", { class: "close", title: "Dismiss", onclick: () => remove(key) }, "✕")),
    el("div", { class: "from" }, from),
  ];
}

async function copy(text, button) {
  await invoke("copy_text", { text });
  button.textContent = "Copied ✓";
}

function onText(ev, key) {
  const copyBtn = el("button", { class: "act primary" }, "Copy");
  copyBtn.addEventListener("click", () => copy(ev.text, copyBtn));
  show(key, [
    ...header("Text came through the portal", `from ${ev.peer.name}`, key),
    el("div", { class: "body" }, ev.text),
    el("div", { class: "actions" }, copyBtn),
  ]);
}

function onUrl(ev, key) {
  const copyBtn = el("button", { class: "act primary" }, "Copy");
  copyBtn.addEventListener("click", () => copy(ev.url, copyBtn));
  show(key, [
    ...header("Link came through the portal", `from ${ev.peer.name}`, key),
    el("div", { class: "body link" }, ev.url),
    el("div", { class: "actions" }, copyBtn,
      el("button", { class: "act", onclick: () => { invoke("open_url", { url: ev.url }); remove(key); } }, "Open")),
  ]);
}

let seq = 0;
const toastListener = listen("toast", ({ payload }) => {
  const key = payload.key ?? `t${++seq}`;
  switch (payload.type) {
    case "text": return onText(payload, key);
    case "url": return onUrl(payload, key);
  }
  // Other kinds (requests, progress, files) are handled by toast-files.js.
  window.dispatchEvent(new CustomEvent("portal-toast", { detail: { payload, key } }));
});

// Exposed for toast-files.js.
window.portalToast = { show, remove, schedule, header, el, formatBytes, cards };
// Pop-ups follow the theme chosen in the main window.
const setTheme = (value) => { if (value?.theme) document.documentElement.dataset.theme = value.theme; };
invoke("get_appearance").then(setTheme, () => {});
const themeListener = listen("appearance", ({ payload }) => setTheme(payload));

// listen() registers asynchronously; cards emitted before it resolves would be
// lost, so only ask for queued cards once it has.
Promise.all([toastListener, themeListener]).finally(() => invoke("toast_ready"));
