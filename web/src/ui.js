// Small building blocks shared by every screen.
import { ICONS } from "./icons.js";
import { t } from "./i18n.js";

const SVGNS = "http://www.w3.org/2000/svg";

// Empty parts (null / false) are simply left out when filling an element, so screens can say
// "show this only if…" inline.
for (const m of ["replaceChildren", "append"]) {
  const orig = Element.prototype[m];
  Element.prototype[m] = function (...kids) {
    return orig.apply(this, kids.flat(Infinity).filter((k) => k !== null && k !== undefined && k !== false));
  };
}

/** Make an element: h("div", {class: "x", onclick}, child, "text", [more]) */
export function h(tag, props, ...kids) {
  const el = document.createElement(tag);
  if (props) {
    for (const [k, v] of Object.entries(props)) {
      if (v === undefined || v === null || v === false) continue;
      if (k === "class") el.className = v;
      else if (k === "style" && typeof v === "object") Object.assign(el.style, v);
      else if (k.startsWith("on") && typeof v === "function") el.addEventListener(k.slice(2).toLowerCase(), v);
      else if (k === "html") throw new Error("no html");
      else if (k === "value") el.value = v;
      else if (k === "checked") el.checked = !!v;
      else if (k === "ref") v(el);
      else el.setAttribute(k, v === true ? "" : String(v));
    }
  }
  add(el, kids);
  return el;
}

function add(el, kids) {
  for (const k of kids.flat(Infinity)) {
    if (k === null || k === undefined || k === false) continue;
    el.append(k instanceof Node ? k : document.createTextNode(String(k)));
  }
}

/** A Roost two-tone icon. */
export function icon(name, size = 20, tone = 0.22) {
  const d = ICONS[name] || ICONS.file;
  const s = document.createElementNS(SVGNS, "svg");
  s.setAttribute("width", size);
  s.setAttribute("height", size);
  s.setAttribute("viewBox", "0 0 24 24");
  s.setAttribute("aria-hidden", "true");
  // Arrows that mean "back" or "forward" turn around in right-to-left languages (style.css).
  if (/^(chevron-left|chevron-right|arrow-left|arrow-right|undo|redo)$/.test(name)) s.classList.add("dir-icon");
  if (d[1] && tone) {
    const p = document.createElementNS(SVGNS, "path");
    p.setAttribute("d", d[1]);
    p.setAttribute("fill", "currentColor");
    p.setAttribute("opacity", tone);
    s.append(p);
  }
  const p = document.createElementNS(SVGNS, "path");
  p.setAttribute("d", d[0]);
  p.setAttribute("fill", "currentColor");
  s.append(p);
  return s;
}

/** Square icon button; the label shows on hover and is read out by screen readers. */
export const ibtn = (label, name, onclick, extra = {}) =>
  h("button", { class: "ibtn " + (extra.class || ""), "aria-label": label, title: label, onclick, disabled: extra.disabled, ...(extra.attrs || {}) }, icon(name, 20, extra.tone ?? 0.22));

export const chip = (text, on, onclick, ic, cls = "") =>
  h("button", { class: `chip ${on ? "on" : ""} ${cls}`, onclick, "aria-pressed": on ? "true" : "false" }, ic ? icon(ic, 16) : null, text);

export const btn = (text, onclick, cls = "", ic) => h("button", { class: "btn " + cls, onclick }, ic ? icon(ic, 18) : null, text);

export const toggle = (on, label, onchange) => {
  const b = h("button", { class: "toggle", "aria-pressed": on ? "true" : "false", "aria-label": label, role: "switch" }, h("span"));
  b.onclick = () => {
    const v = b.getAttribute("aria-pressed") !== "true";
    b.setAttribute("aria-pressed", v ? "true" : "false");
    onchange(v);
  };
  return b;
};

/** An empty circle, or a filled one with a tick when it is selected. */
export const tickMark = (on) => h("span", { class: "rtick" + (on ? " on" : ""), "aria-hidden": "true" }, on ? icon("check", 16, 0) : null);

export const KIND_ICON = {
  folder: "folder", file: "file", image: "image", svg: "image", video: "file-video", sound: "file-sound", zip: "file-zip",
  pdf: "file-pdf", office: "file", code: "file-code", drawing: "file-drawing", lock: "lock", nas: "network-drive",
};

export const tile = (kind, size = 44, isz = 22, ic) =>
  h("div", { class: `tile k-${kind}`, style: { width: size + "px", height: size + "px" } }, icon(ic || KIND_ICON[kind] || "file", isz, 0.3));

export function bytes(n) {
  if (!n) return "\u2066" + "0 " + t("bytes") + "\u2069";
  const u = ["bytes", "KB", "MB", "GB", "TB"];
  let i = 0;
  let f = n;
  while (f >= 1000 && i < 4) { f /= 1000; i++; }
  // Wrapped in invisible isolate marks, so "3.1 MB" stays in that order inside Arabic text.
  return "\u2066" + (i === 0 ? `${n} ${t("bytes")}` : `${f >= 100 ? f.toFixed(0) : f.toFixed(1)} ${u[i]}`) + "\u2069";
}

/** For small tiles: today is just the time, so it stays on one line. */
export function whenShort(ts) {
  const d = new Date(ts * 1000), now = new Date();
  if (!ts || d.toDateString() !== now.toDateString()) return when(ts);
  return d.toLocaleTimeString(document.documentElement.lang || "en", { hour: "numeric", minute: "2-digit" }).replace(/\s/g, "\u00a0");
}

export function when(ts) {
  if (!ts) return "";
  const d = new Date(ts * 1000);
  const now = new Date();
  const lang = document.documentElement.lang || "en";
  const time = d.toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit" });
  const day = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = (day(now) - day(d)) / 86400000;
  if (diff === 0) return `${t("Today")} ${time}`;
  if (diff === 1) return t("Yesterday");
  return d.toLocaleDateString(lang, { day: "numeric", month: "short", year: d.getFullYear() === now.getFullYear() ? undefined : "numeric" });
}

export function ago(ts) {
  const s = Math.max(0, Date.now() / 1000 - ts);
  if (s < 60) return t("just now");
  const n = (d) => Math.round(s / d);
  if (s < 3600) return t("{n} minutes ago", { n: n(60) });
  if (s < 86400) return t("{n} hours ago", { n: n(3600) });
  return t("{n} days ago", { n: n(86400) });
}

// ---------- sheets, toasts and questions ----------

let root;
export const setRoot = (el) => (root = el);

/** Redraw a screen without losing your place: every scrolling part keeps where it was. */
export function swap(root, ...kids) {
  const tops = [...root.querySelectorAll(".scroll")].map((el) => el.scrollTop);
  const focused = document.activeElement?.getAttribute?.("aria-label");
  root.replaceChildren(...kids);
  [...root.querySelectorAll(".scroll")].forEach((el, i) => { if (tops[i]) el.scrollTop = tops[i]; });
  if (focused && root.contains(document.activeElement) === false) {
    // Keep the keyboard on the same control when it is drawn again.
    const again = [...root.querySelectorAll("[aria-label]")].find((el) => el.getAttribute("aria-label") === focused && el.tagName === "BUTTON");
    if (again && !document.querySelector(".sheet-wrap")) again.focus({ preventScroll: true });
  }
}

/**
 * A half-height sheet from the bottom (a centred card on tablets). Returns a close function.
 * build(close, redraw): call redraw() to show a choice inside the sheet without closing it.
 */
export function sheet(build, opts = {}) {
  const wrap = h("div", { class: "sheet-wrap", role: "dialog", "aria-modal": "true" });
  const close = () => {
    wrap.remove();
    document.removeEventListener("keydown", onKey);
    opts.onclose?.();
  };
  const onKey = (e) => e.key === "Escape" && close();
  const box = h("section", { class: "sheet", style: opts.height ? { minHeight: opts.height } : null }, h("div", { class: "handle" }));
  wrap.append(box);
  // Tapping outside closes the sheet on finger lift and swallows that tap, so it never also presses the file or
  // button underneath (closing on finger-down let the phone's click land on whatever was below).
  // Both the press and the lift must be outside: dragging from outside into the sheet (or out of it) keeps it open.
  let downOutside = false, upOutside = false;
  wrap.addEventListener("pointerdown", (e) => { downOutside = e.target === wrap; });
  wrap.addEventListener("pointerup", (e) => { upOutside = e.target === wrap; });
  wrap.addEventListener("click", (e) => {
    if (e.target !== wrap) return;
    e.preventDefault(); e.stopPropagation();
    if (!downOutside || !upOutside) return;
    close();
  });
  const handle = box.firstChild;
  const redraw = () => { box.replaceChildren(handle); add(box, [build(close, redraw)]); };
  add(box, [build(close, redraw)]);
  root.append(wrap);
  document.addEventListener("keydown", onKey);
  setTimeout(() => box.querySelector("input:not([type=checkbox]),button.primary,button")?.focus({ preventScroll: true }), 30);
  return close;
}

export const sheetTitle = (title, sub) => h("div", { style: { display: "flex", flexDirection: "column", gap: "4px" } }, h("h1", null, title), sub ? h("div", { class: "muted", style: { fontSize: "14px" } }, sub) : null);

let toastTimer;
export function toast(msg, opts = {}) {
  root.querySelector(".toast")?.remove();
  clearTimeout(toastTimer);
  const el = h("div", { class: "toast " + (opts.bad ? "bad" : ""), role: "status" }, h("span", null, msg), opts.action ? h("button", { onclick: () => { opts.action.run(); el.remove(); } }, opts.action.label) : null);
  root.append(el);
  toastTimer = setTimeout(() => el.remove(), opts.ms || 4500);
}

/** Ask a short question with up to three answers. Resolves to the chosen value (or null). */
export function ask(title, sub, answers) {
  return new Promise((res) => {
    let done = false;
    sheet(
      (close) => [
        sheetTitle(title, sub),
        h("div", { style: { display: "flex", flexDirection: "column", gap: "8px" } },
          answers.map((a) => h("button", { class: "btn big " + (a.cls || ""), onclick: () => { done = true; close(); res(a.value); } }, a.icon ? icon(a.icon, 20) : null, a.label))),
      ],
      { onclose: () => !done && res(null) },
    );
  });
}

/** Ask for a name. */
export function askText(title, label, value = "", okLabel = t("Save")) {
  return new Promise((res) => {
    let done = false;
    sheet(
      (close) => {
        const inp = h("input", { value, "aria-label": label, autocomplete: "off", spellcheck: "false" });
        const ok = () => { done = true; close(); res(inp.value.trim() || null); };
        inp.addEventListener("keydown", (e) => e.key === "Enter" && ok());
        setTimeout(() => { inp.focus({ preventScroll: true }); const dot = value.lastIndexOf("."); inp.setSelectionRange(0, dot > 0 ? dot : value.length); }, 40);
        return [sheetTitle(title), h("label", { class: "field" }, label, inp), h("div", { class: "row-flex" }, btn(t("Cancel"), () => close(), "big flex"), btn(okLabel, ok, "primary big flex"))];
      },
      { onclose: () => !done && res(null) },
    );
  });
}

/**
 * A file name that wraps at sensible places: after "_", "-", "." or a space, so "custom_components"
 * becomes "custom_ / components" instead of "custom_component / s". Plain text, never HTML.
 */
export function nameText(name) {
  const parts = String(name).split(/(?<=[_\-.])/);
  const out = [];
  parts.forEach((p, i) => { out.push(document.createTextNode(p)); if (i < parts.length - 1) out.push(document.createElement("wbr")); });
  return out;
}

/** Press and hold (or right-click) for lists that are redrawn while the finger or mouse is still down. */
let holdOn = false, holdAt = 0;
["pointerup", "pointercancel"].forEach((ev) => document.addEventListener(ev, () => { if (holdOn) { holdOn = false; holdAt = Date.now(); } }, true));
/** The click that ends a press and hold should do nothing more. */
export const heldNow = () => holdOn || Date.now() - holdAt < 350;
export function hold(run) {
  let timer = null, x = 0, y = 0;
  const stop = () => { clearTimeout(timer); timer = null; };
  return {
    onpointerdown: (ev) => { stop(); if (ev.button || ev.target.closest("button")) return; x = ev.clientX; y = ev.clientY; timer = setTimeout(() => { timer = null; holdOn = true; run(); }, 520); },
    onpointerup: stop, onpointercancel: stop, onpointerleave: stop,
    onpointermove: (ev) => { if (timer && Math.hypot(ev.clientX - x, ev.clientY - y) > 10) stop(); },
    oncontextmenu: (ev) => { ev.preventDefault(); if (ev.pointerType === "touch" || heldNow()) return; stop(); run(); },
  };
}
