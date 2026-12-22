// Home Assistant help inside the code editor: template colours, tap a device for its state, open an !include,
// suggestions for triggers, conditions and each action's settings, !secret names, and the list of automations.
import { t } from "../i18n.js";
import { h } from "../ui.js";
import { get } from "../api.js";
import { go } from "../main.js";
import { parentOf } from "../state.js";
import { EditorView, ViewPlugin, Decoration, MatchDecorator, showTooltip } from "@codemirror/view";
import { StateField } from "@codemirror/state";

// ---------- templates ({{ … }}, {% … %}, {# … #}) get their own colour ----------
const jinjaDeco = new MatchDecorator({
  regexp: /\{\{.*?\}\}|\{%.*?%\}|\{#.*?#\}/g,
  decoration: () => Decoration.mark({ class: "cm-jinja" }),
});
export const jinjaMarks = ViewPlugin.fromClass(class {
  constructor(view) { this.decorations = jinjaDeco.createDeco(view); }
  update(u) { this.decorations = jinjaDeco.updateDeco(u, this.decorations); }
}, { decorations: (v) => v.decorations });

// ---------- tap (or click) on a device or an !include: a small card above it ----------
/** Works by where the cursor is, so it works with a finger as well as a mouse. */
export function tapInfo(getKnown, filePath, devices = true) {
  const card = (state) => {
    const sel = state.selection.main;
    if (!sel.empty) return null;
    const line = state.doc.lineAt(sel.head);
    const at = sel.head - line.from;
    // !include file.yaml / !include_dir_merge_named folder
    const inc = /!(include(?:_dir_[a-z_]+)?)\s+(['"]?)([^'"#\s]+)\2/.exec(line.text);
    if (inc && at >= inc.index && at <= inc.index + inc[0].length) {
      const target = joinPath(parentOf(filePath), inc[3]);
      const folder = inc[1] !== "include";
      return {
        pos: line.from + inc.index, above: true, strictSide: false,
        create: () => ({ dom: h("div", { class: "cm-devinfo" },
          h("b", null, inc[3]),
          h("button", { class: "cm-open", onmousedown: (e) => e.preventDefault(), onclick: () => go(folder ? `files/${target}` : `edit/${target}`) }, folder ? t("Open this folder") : t("Open this file"))) }),
      };
    }
    const known = getKnown();
    if (!devices || !known?.entities.length) return null;
    for (const m of line.text.matchAll(/[a-z_]+\.[a-z0-9_]+/g)) {
      if (at < m.index || at > m.index + m[0].length) continue;
      const e = known.entities.find((x) => x.id === m[0]);
      if (!e) return null;
      return {
        pos: line.from + m.index, above: true, strictSide: false,
        create: () => ({ dom: h("div", { class: "cm-devinfo" }, h("b", null, e.name), h("span", null, e.id), h("span", { class: "st" }, t("Now: {state}", { state: e.state || "?" }))) }),
      };
    }
    return null;
  };
  return StateField.define({
    create: (s) => card(s),
    update: (v, tr) => (tr.docChanged || tr.selection ? card(tr.state) : v),
    provide: (f) => showTooltip.from(f),
  });
}

/** "packages" + "../x.yaml" → a place path, never leaving the place it started in. */
function joinPath(dir, rel) {
  const parts = dir.split("/").filter(Boolean);
  const place = parts[0];
  for (const p of rel.split("/")) {
    if (!p || p === ".") continue;
    if (p === "..") { if (parts.length > 1) parts.pop(); } else parts.push(p);
  }
  if (parts[0] !== place) parts.unshift(place);
  return parts.join("/");
}

// ---------- suggestions for the words Home Assistant expects ----------
// From Home Assistant's own documentation: the kinds of trigger and condition, and the run modes.
const TRIGGERS = ["state", "numeric_state", "time", "time_pattern", "sun", "event", "homeassistant", "template", "zone", "device", "mqtt", "webhook", "tag", "calendar", "geo_location", "conversation", "persistent_notification"];
const CONDITIONS = ["state", "numeric_state", "template", "time", "sun", "zone", "trigger", "device", "and", "or", "not"];
const MODES = "single restart queued parallel".split(" ");

let actionInfo = null;
export function loadActionInfo() {
  if (!actionInfo) actionInfo = get("editor/actions").then((r) => r.actions || {}).catch(() => ({}));
  return actionInfo;
}

const indentOf = (s) => s.length - s.trimStart().length;

/** The action a "data:" block belongs to: look up for "data:" above, then its "action:" next to it. */
function actionAbove(state, lineNo, indent) {
  for (let n = lineNo - 1; n >= 1 && n > lineNo - 60; n--) {
    const text = state.doc.line(n).text;
    if (!text.trim() || text.trim().startsWith("#")) continue;
    const ind = indentOf(text);
    if (ind >= indent) continue;
    if (!/^\s*(-\s+)?data:\s*$/.test(text)) return null;
    // "data:" found: its neighbours at the same level hold "action: x.y".
    const level = indentOf(text.replace(/^(\s*)-\s+/, "$1  "));
    for (let k = n - 1; k >= 1 && k > n - 30; k--) {
      const tx = state.doc.line(k).text;
      const li = indentOf(tx.replace(/^(\s*)-\s+/, "$1  "));
      const m = /^\s*(?:-\s+)?(?:action|service):\s*([a-z_]+\.[a-z0-9_]+)/.exec(tx);
      if (m && li === level) return m[1];
      if (li < level && tx.trim()) break;
    }
    for (let k = n + 1; k <= state.doc.lines && k < n + 30; k++) {
      const tx = state.doc.line(k).text;
      const li = indentOf(tx.replace(/^(\s*)-\s+/, "$1  "));
      if (li < level && tx.trim()) break;
      const m = /^\s*(?:-\s+)?(?:action|service):\s*([a-z_]+\.[a-z0-9_]+)/.exec(tx);
      if (m && li === level) return m[1];
    }
    return null;
  }
  return null;
}

export function haCompletion(ctx) {
  const line = ctx.state.doc.lineAt(ctx.pos);
  const before = line.text.slice(0, ctx.pos - line.from);
  const value = (list, m, type) => ({ from: ctx.pos - m.length, options: list.filter((x) => x.startsWith(m)).map((x) => ({ label: x, type })), validFor: /^[a-z_]*$/ });
  let m;
  if ((m = /^\s*(?:-\s+)?(?:trigger|platform):\s*([a-z_]*)$/.exec(before))) return value(TRIGGERS, m[1], "keyword");
  if ((m = /^\s*(?:-\s+)?condition:\s*([a-z_]*)$/.exec(before))) return value(CONDITIONS, m[1], "keyword");
  if ((m = /^\s*mode:\s*([a-z_]*)$/.exec(before))) return value(MODES, m[1], "keyword");
  // A setting name inside "data:" under an action: what that action takes, with what each does.
  if ((m = /^(\s+)([a-z_]*)$/.exec(before))) {
    const act = actionAbove(ctx.state, line.number, m[1].length);
    if (!act) return null;
    return loadActionInfo().then((info) => {
      const fields = info[act]?.fields || {};
      const opts = Object.entries(fields).filter(([k]) => k.startsWith(m[2])).map(([k, f]) => ({
        label: k, apply: k + ": ", type: "property", boost: f.required ? 1 : 0,
        detail: f.required ? t("needed") : "", info: [f.name, f.description, f.example != null ? t("For example: {x}", { x: String(f.example) }) : ""].filter(Boolean).join("\n"),
      }));
      return opts.length ? { from: ctx.pos - m[2].length, options: opts, validFor: /^[a-z_]*$/ } : null;
    });
  }
  return null;
}

/** What an action does, shown beside its name in the suggestions. */
export async function actionDetail(name) {
  const info = await loadActionInfo();
  return info[name]?.description || info[name]?.name || "";
}

// ---------- !secret ----------
let secrets = null;
export function loadSecrets() {
  if (!secrets) secrets = get("editor/secrets").then((r) => r.names || []).catch(() => null);
  return secrets;
}
export function secretCompletion(ctx) {
  const line = ctx.state.doc.lineAt(ctx.pos);
  const m = /!secret\s+([A-Za-z0-9_-]*)$/.exec(line.text.slice(0, ctx.pos - line.from));
  if (!m) return null;
  return loadSecrets().then((names) => (names?.length ? { from: ctx.pos - m[1].length, options: names.filter((n) => n.startsWith(m[1])).map((n) => ({ label: n, type: "constant" })), validFor: /^[A-Za-z0-9_-]*$/ } : null));
}
/** A `!secret name` that secrets.yaml doesn't have: Home Assistant would refuse to start with it. */
export async function missingSecrets(text) {
  const names = await loadSecrets();
  if (!names) return [];
  const out = [];
  text.split("\n").forEach((l, i) => {
    for (const m of l.matchAll(/!secret\s+([A-Za-z0-9_-]+)/g)) {
      if (!names.includes(m[1])) out.push({ line: i + 1, col: m.index + 1, level: "error", message: t("secrets.yaml has no “{name}”.", { name: m[1] }) });
    }
  });
  return out;
}

// ---------- the list of automations, scripts or sections in a file ----------
export function outline(text) {
  const out = [];
  const lines = text.split("\n");
  const isList = lines.some((l) => /^-\s/.test(l));
  lines.forEach((l, i) => {
    let m;
    if (isList && (m = /^\s{0,4}(?:-\s+)?alias:\s*["']?(.*?)["']?\s*$/.exec(l))) out.push({ line: i + 1, label: m[1] || "?" });
    else if (!isList && (m = /^([A-Za-z0-9_]+):/.exec(l))) {
      // A script or a top-level section; a script's alias reads better when it has one.
      const alias = lines.slice(i + 1, i + 6).map((x) => /^\s+alias:\s*["']?(.*?)["']?\s*$/.exec(x)).find(Boolean);
      out.push({ line: i + 1, label: alias ? alias[1] : m[1], sub: alias ? m[1] : "" });
    }
  });
  return out;
}

// ---------- which reload a saved file needs (the server decides the same way) ----------
export function reloadLabel(path) {
  if (!path.startsWith("config/") || !/\.ya?ml$/i.test(path)) return null;
  const rel = path.slice(7);
  if (rel.startsWith(".storage/") || rel.startsWith("custom_components/")) return null;
  return {
    "automations.yaml": t("Reload automations"), "scripts.yaml": t("Reload scripts"), "scenes.yaml": t("Reload scenes"),
    "groups.yaml": t("Reload groups"), "customize.yaml": t("Reload customisations"),
  }[rel] || (rel.startsWith("themes/") ? t("Reload themes") : t("Reload all YAML"));
}

export const haTheme = EditorView.baseTheme({
  ".cm-jinja": { background: "color-mix(in srgb, #8A4FD8 12%, transparent)", borderRadius: "3px" },
  ".cm-open": { marginTop: "6px", padding: "6px 12px", borderRadius: "10px", border: "0", background: "var(--ink)", color: "var(--bg)", fontWeight: 600, fontSize: "13px" },
});
