// File requests, progress, and arrivals in the Portal pop-up.
// - A request card asks Allow / Deny, with "Always allow from this device".
// - Progress shows only if the transfer is still running after ~1 s.
// - A finished transfer leaves a card the user can open later.
"use strict";

(() => {
  const { invoke } = window.__TAURI__.core;
  const { show, remove, header, el, formatBytes, cards } = window.portalToast;
  const PROGRESS_DELAY = 1000;
  const transfers = new Map(); // transferId -> { peer, total, items, timer, shown }

  function fileList(items) {
    const list = el("ul", { class: "files" });
    for (const item of items.slice(0, 5)) {
      list.append(el("li", { class: item.risky ? "warn" : "" },
        `${item.name} · ${formatBytes(item.size)}${item.risky ? " · potentially unsafe" : ""}`));
    }
    if (items.length > 5) list.append(el("li", {}, `and ${items.length - 5} more`));
    return list;
  }

  function onRequest(ev) {
    const key = `req${ev.transferId}`;
    const always = el("input", { type: "checkbox" });
    const answer = (accept) => {
      invoke("respond_transfer", { transferId: ev.transferId, accept, always: always.checked });
      remove(key);
    };
    const risky = ev.items.some((i) => i.risky);
    show(key, [
      ...header(`${ev.peer.name} wants to send ${ev.items.length} file${ev.items.length === 1 ? "" : "s"}`,
        `${formatBytes(ev.total)} through the portal`, key),
      fileList(ev.items),
      risky ? el("div", { class: "meta" }, "Contains a potentially unsafe file. Portal never opens files for you.") : null,
      el("label", { class: "always" }, always, `Always allow from ${ev.peer.name}`),
      el("div", { class: "actions" },
        el("button", { class: "act primary", onclick: () => answer(true) }, "Allow"),
        el("button", { class: "act danger", onclick: () => answer(false) }, "Deny")),
    ], { sticky: true });
  }

  function progressCard(id) {
    const t = transfers.get(id);
    if (!t || t.done) return;
    t.shown = true;
    t.bar = el("div");
    t.meta = el("div", { class: "meta" }, `${formatBytes(t.progress || 0)} of ${formatBytes(t.total)}`);
    show(`xfer${id}`, [
      ...header("Coming through the portal…", `${t.items} item${t.items === 1 ? "" : "s"} from ${t.peer}`, `xfer${id}`),
      el("div", { class: "bar" }, t.bar),
      t.meta,
    ], { sticky: true });
    paint(id);
  }

  function paint(id) {
    const t = transfers.get(id);
    if (!t || !t.shown || !t.bar) return;
    const pct = t.total ? Math.min(100, (100 * (t.progress || 0)) / t.total) : 100;
    t.bar.style.width = `${pct}%`;
    t.meta.textContent = `${formatBytes(t.progress || 0)} of ${formatBytes(t.total)}`;
  }

  function onStarted(ev) {
    if (!ev.incoming) return;
    const id = ev.transferId;
    transfers.set(id, { peer: ev.peer.name, total: ev.total, items: ev.items, progress: 0 });
    transfers.get(id).timer = setTimeout(() => progressCard(id), PROGRESS_DELAY);
  }

  function onProgress(ev) {
    const t = transfers.get(ev.transferId);
    if (!t) return;
    t.progress = ev.done;
    t.total = ev.total;
    paint(ev.transferId);
  }

  function onCompleted(ev) {
    if (!ev.incoming) return;
    const t = transfers.get(ev.transferId);
    if (t) {
      clearTimeout(t.timer);
      t.done = true;
    }
    const key = `xfer${ev.transferId}`;
    const items = ev.items.map((i) => ({ name: i.name, size: i.size, risky: i.risky }));
    const first = ev.items[0];
    show(key, [
      ...header(`Received ${ev.items.length} file${ev.items.length === 1 ? "" : "s"}`, `from ${ev.peer.name}`, key),
      fileList(items),
      el("div", { class: "actions" },
        first ? el("button", { class: "act primary", onclick: () => { invoke("reveal", { path: first.path }); remove(key); } }, "Show in folder") : null,
        el("button", { class: "act", onclick: () => remove(key) }, "Later")),
    ], { sticky: true });
    transfers.delete(ev.transferId);
  }

  function onFailed(ev) {
    const t = transfers.get(ev.transferId);
    if (t) {
      clearTimeout(t.timer);
      t.done = true;
      transfers.delete(ev.transferId);
      const key = `xfer${ev.transferId}`;
      show(key, [
        ...header("Transfer did not finish", `from ${t.peer}`, key),
        el("div", { class: "body" }, ev.reason),
      ], { kind: "failed" });
      return;
    }
    if (/declined/i.test(ev.reason)) {
      const key = `fail${ev.transferId}`;
      show(key, [...header("The other device declined", "Nothing was sent", key)], { kind: "failed" });
    }
  }

  function onError(ev, key) {
    show(key, [...header(ev.title || "Portal", "", key), el("div", { class: "body" }, ev.text || "")], { kind: "failed" });
  }

  window.addEventListener("portal-toast", ({ detail: { payload, key } }) => {
    switch (payload.type) {
      case "transferRequest": return onRequest(payload);
      case "transferStarted": return onStarted(payload);
      case "progress": return onProgress(payload);
      case "transferCompleted": return onCompleted(payload);
      case "transferFailed": return onFailed(payload);
      case "error": return onError(payload, key);
    }
  });

  void cards;
})();
