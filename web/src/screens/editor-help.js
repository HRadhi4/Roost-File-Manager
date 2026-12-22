// Helpers that make the code editor easy: the selection bar, "select more", problems shown on their own
// line, checks for devices that don't exist, device info on hover and action names as you type.
import { t } from "../i18n.js";
import { h, icon } from "../ui.js";
import { StateField, StateEffect, EditorSelection } from "@codemirror/state";
import { EditorView, Decoration, WidgetType, showTooltip, hoverTooltip } from "@codemirror/view";
import { toggleComment, indentMore, indentLess } from "@codemirror/commands";

// ---------- problems shown at the end of their line ----------
export const setLens = StateEffect.define();

class LensWidget extends WidgetType {
  constructor(level, text, row) { super(); this.level = level; this.text = text; this.row = row; }
  eq(o) { return o.level === this.level && o.text === this.text && o.row === this.row; }
  toDOM() {
    // On phones the message is its own row under the line; on wider screens it follows the code.
    return this.row
      ? h("div", { class: "cm-lensrow", "aria-hidden": "true" }, h("span", { class: `cm-lens cm-lens-${this.level}` }, this.text))
      : h("span", { class: `cm-lens cm-lens-${this.level}`, "aria-hidden": "true" }, this.text);
  }
  ignoreEvent() { return true; }
}

/** One short message at the end of each line that has a problem, like VS Code's Error Lens. */
export const lensField = StateField.define({
  create: () => Decoration.none,
  update(deco, tr) {
    deco = deco.map(tr.changes);
    for (const e of tr.effects) {
      if (!e.is(setLens)) continue;
      const byLine = new Map();
      for (const p of e.value) {
        if (p.line < 1 || p.line > tr.state.doc.lines) continue;
        const was = byLine.get(p.line);
        // An error wins over a note on the same line.
        if (!was || (was.level !== "error" && p.level === "error")) byLine.set(p.line, p);
      }
      const row = window.innerWidth < 760;
      const marks = [...byLine.values()].sort((a, b) => a.line - b.line).map((p) => {
        const line = tr.state.doc.line(p.line);
        return Decoration.widget({ widget: new LensWidget(p.level === "error" ? "error" : "warning", p.text, row), side: 1, block: row }).range(line.to);
      });
      deco = Decoration.set(marks);
    }
    return deco;
  },
  provide: (f) => EditorView.decorations.from(f),
});

// ---------- select more: word, then line, then the block it belongs to, then everything ----------
export function selectMore(view) {
  const { state } = view;
  const sel = state.selection.main;
  const doc = state.doc;
  const lineA = doc.lineAt(sel.from);
  const lineB = doc.lineAt(sel.to);
  const pick = (from, to) => { view.dispatch({ selection: EditorSelection.single(from, to), scrollIntoView: true }); view.focus(); return true; };
  // 1. The word under the cursor.
  if (sel.empty) {
    const w = state.wordAt(sel.head);
    if (w) return pick(w.from, w.to);
  }
  // 2. The whole line (or lines).
  if (sel.from !== lineA.from || sel.to !== lineB.to) return pick(lineA.from, lineB.to);
  // 3. The block: the line above with less indentation and everything indented under it.
  const ind = (l) => (/^\s*/.exec(l.text)[0].length);
  const blank = (l) => !l.text.trim();
  let top = lineA.number;
  const base = ind(lineA);
  while (top > 1) {
    const prev = doc.line(top - 1);
    if (blank(prev)) { top--; continue; }
    if (ind(prev) < base) { top--; break; }
    top--;
  }
  const head = doc.line(top);
  const headInd = ind(head);
  let end = lineB.number;
  while (end < doc.lines) {
    const next = doc.line(end + 1);
    if (!blank(next) && ind(next) <= headInd) break;
    end++;
  }
  while (end > top && blank(doc.line(end))) end--;
  const from = head.from;
  const to = doc.line(end).to;
  if (from < sel.from || to > sel.to) return pick(from, to);
  // 4. Everything.
  return pick(0, doc.length);
}

// ---------- the small bar over selected text ----------
function selectionBar(view) {
  const run = (fn) => (e) => { e.preventDefault(); fn(); view.focus(); };
  const sel = () => view.state.sliceDoc(view.state.selection.main.from, view.state.selection.main.to);
  const copy = async () => { try { await navigator.clipboard.writeText(sel()); } catch { document.execCommand("copy"); } };
  const cut = async () => { await copy(); view.dispatch(view.state.replaceSelection("")); };
  const paste = async () => { try { const text = await navigator.clipboard.readText(); view.dispatch(view.state.replaceSelection(text)); } catch { document.execCommand("paste"); } };
  const b = (label, ic, fn) => h("button", { class: "cm-selbtn", title: label, "aria-label": label, onpointerdown: (e) => e.preventDefault(), onclick: run(fn) }, icon(ic, 18), h("span", null, label));
  const ro = view.state.readOnly;
  return h("div", { class: "cm-selbar", role: "toolbar", "aria-label": t("Selected text") },
    b(t("Copy"), "copy", copy),
    ro ? null : b(t("Cut"), "crop", cut),
    ro ? null : b(t("Paste"), "download", paste),
    b(t("Select more"), "expand", () => selectMore(view)),
    ro ? null : b(t("Comment"), "text", () => toggleComment(view)),
    ro ? null : b(t("Indent less"), "arrow-left", () => indentLess(view)),
    ro ? null : b(t("Indent more"), "arrow-right", () => indentMore(view)));
}

/** Shows the bar under the selection whenever some text is chosen. */
export const selectionBarField = StateField.define({
  create: () => null,
  update(v, tr) {
    const s = tr.state.selection.main;
    if (s.empty || tr.state.selection.ranges.length > 1) return null;
    return { pos: s.to, above: false, strictSide: false, arrow: false, create: (view) => ({ dom: selectionBar(view), offset: { x: 0, y: 8 } }) };
  },
  provide: (f) => showTooltip.from(f),
});

// ---------- devices that don't exist ----------
const FILE_ENDS = /^(yaml|yml|json|py|js|jinja|j2|txt|md|png|jpg|jpeg|svg|mp3|mp4|log|db|html|css)$/;

/** How far apart two names are (letters added, removed or changed). */
function distance(a, b) {
  if (Math.abs(a.length - b.length) > 6) return 99;
  const row = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    let prev = row[0];
    row[0] = i;
    for (let j = 1; j <= b.length; j++) {
      const keep = row[j];
      row[j] = Math.min(row[j] + 1, row[j - 1] + 1, prev + (a[i - 1] === b[j - 1] ? 0 : 1));
      prev = keep;
    }
  }
  return row[b.length];
}

/**
 * Finds device names (like light.kitchn) that Home Assistant doesn't have, and the closest real one.
 * Only names whose first part is a real kind of device are checked, so file names and the like are left alone.
 */
export function unknownDevices(text, known) {
  if (!known || !known.entities.length) return [];
  const ids = new Set(known.entities.map((e) => e.id));
  const actions = new Set(known.services || []);
  const domains = new Set(known.entities.map((e) => e.id.split(".")[0]));
  const out = [];
  const lines = text.split("\n");
  for (let n = 0; n < lines.length; n++) {
    const line = lines[n];
    const code = line.replace(/(^|\s)#.*$/, "$1");
    for (const m of code.matchAll(/(?<![\w.\-/])([a-z_]+)\.([a-z0-9_]+)(?![\w.\-/(])/g)) {
      const [whole, domain, obj] = m;
      if (!domains.has(domain) || FILE_ENDS.test(obj) || ids.has(whole) || actions.has(whole)) continue;
      // After "action:" or "service:" it is an action name, which is checked against actions only.
      if (/\b(action|service)\s*:\s*$/.test(code.slice(0, m.index))) {
        if (!actions.size || actions.has(whole)) continue;
        const best = [...actions].filter((a) => a.startsWith(domain + ".")).map((a) => [a, distance(whole, a)]).sort((a, b) => a[1] - b[1])[0];
        out.push({ line: n + 1, col: m.index + 1, level: "warning", kind: "action", name: whole, fix: best && best[1] <= 3 ? [whole, best[0]] : null });
        continue;
      }
      const best = known.entities.filter((e) => e.id.startsWith(domain + ".")).map((e) => [e.id, distance(whole, e.id)]).sort((a, b) => a[1] - b[1])[0];
      out.push({ line: n + 1, col: m.index + 1, level: "warning", kind: "device", name: whole, fix: best && best[1] <= 3 ? [whole, best[0]] : null });
    }
  }
  return out.slice(0, 200);
}

// ---------- device info on hover ----------
export function deviceHover(getKnown) {
  return hoverTooltip((view, pos) => {
    const known = getKnown();
    if (!known?.entities.length) return null;
    const line = view.state.doc.lineAt(pos);
    for (const m of line.text.matchAll(/[a-z_]+\.[a-z0-9_]+/g)) {
      const from = line.from + m.index;
      const to = from + m[0].length;
      if (pos < from || pos > to) continue;
      const e = known.entities.find((x) => x.id === m[0]);
      if (!e) return null;
      return {
        pos: from, end: to, above: true,
        create: () => ({ dom: h("div", { class: "cm-devinfo" }, h("b", null, e.name), h("span", null, e.id), h("span", { class: "st" }, t("Now: {state}", { state: e.state || "?" }))) }),
      };
    }
    return null;
  });
}

// ---------- action names as you type ----------
export function actionCompletion(getKnown) {
  return (ctx) => {
    const before = ctx.state.doc.lineAt(ctx.pos).text.slice(0, ctx.pos - ctx.state.doc.lineAt(ctx.pos).from);
    const m = /\b(action|service)\s*:\s*([a-z_.0-9]*)$/.exec(before);
    if (!m) return null;
    const known = getKnown();
    const list = known?.services || [];
    if (!list.length) return null;
    const word = m[2];
    return {
      from: ctx.pos - word.length,
      // What each action does, from Home Assistant, shown beside the list.
      options: list.filter((s) => s.includes(word)).slice(0, 100).map((s) => ({ label: s, type: "function", boost: s.startsWith(word) ? 1 : 0,
        info: (c) => import("./editor-ha.js").then((m) => m.actionDetail(c.label)).then((d) => (d ? document.createTextNode(d) : null)) })),
      validFor: /^[a-z0-9_.]*$/,
    };
  };
}
