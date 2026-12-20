// The easy code editor (the Editor mockup).
import { get, post } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, ibtn, btn, sheet, sheetTitle, toast, ask, ago } from "../ui.js";
import { nameOf, parentOf } from "../state.js";
import { go, isTablet, toggleFullscreen } from "../main.js";
import { guarded, fail, prettyPath } from "../actions.js";

import { EditorState, Compartment } from "@codemirror/state";
import { EditorView, keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter, drawSelection } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab, undo, redo, undoDepth, redoDepth } from "@codemirror/commands";
import { indentUnit, syntaxHighlighting, HighlightStyle, bracketMatching, foldGutter, indentOnInput, StreamLanguage } from "@codemirror/language";
import { searchKeymap, openSearchPanel, highlightSelectionMatches } from "@codemirror/search";
import { linter, lintGutter, forceLinting } from "@codemirror/lint";
import { autocompletion, completionKeymap, closeBrackets } from "@codemirror/autocomplete";
import { tags } from "@lezer/highlight";
import { yaml } from "@codemirror/lang-yaml";
import { json } from "@codemirror/lang-json";
import { javascript } from "@codemirror/lang-javascript";
import { python } from "@codemirror/lang-python";
import { css } from "@codemirror/lang-css";
import { html } from "@codemirror/lang-html";
import { markdown } from "@codemirror/lang-markdown";
import { unifiedMergeView } from "@codemirror/merge";

const LANG = { yaml, yml: yaml, json, js: javascript, mjs: javascript, ts: () => javascript({ typescript: true }), py: python, css, html, htm: html, md: markdown, svg: html, xml: html };

const roostHighlight = HighlightStyle.define([
  { tag: [tags.propertyName, tags.definition(tags.propertyName), tags.keyword], color: "var(--hl-key)" },
  { tag: [tags.string, tags.special(tags.string)], color: "var(--hl-str)" },
  { tag: [tags.number, tags.bool, tags.null, tags.atom, tags.literal, tags.variableName, tags.content, tags.attributeValue], color: "var(--hl-val)" },
  { tag: [tags.comment, tags.lineComment], color: "var(--muted)", fontStyle: "italic" },
  { tag: [tags.punctuation, tags.separator, tags.bracket], color: "#776F62" },
  { tag: [tags.typeName, tags.tagName, tags.className], color: "var(--hl-key)" },
  { tag: tags.meta, color: "var(--k-sound)" },
]);

const theme = EditorView.theme({
  "&": { backgroundColor: "var(--card)", color: "var(--ink)", height: "100%" },
  ".cm-content": { caretColor: "#C27A12", padding: "16px 0" },
  ".cm-cursor": { borderLeftColor: "#C27A12", borderLeftWidth: "2px" },
  ".cm-gutters": { backgroundColor: "var(--card)", color: "#776F62", border: "none" },
  ".cm-activeLine": { backgroundColor: "var(--hi)" },
  ".cm-activeLineGutter": { backgroundColor: "var(--hi)" },
  ".cm-lineNumbers .cm-gutterElement": { padding: "0 14px 0 10px", minWidth: "40px" },
  ".cm-selectionBackground, &.cm-focused .cm-selectionBackground": { backgroundColor: "rgba(242,184,75,0.35) !important" },
  ".cm-tooltip": { border: "1px solid var(--line)", borderRadius: "14px", background: "var(--card)", boxShadow: "0 12px 30px rgba(30,28,24,0.14)", overflow: "hidden" },
  ".cm-tooltip-autocomplete > ul > li": { padding: "8px 12px", fontFamily: "var(--font)", fontSize: "14px" },
  ".cm-tooltip-autocomplete > ul > li[aria-selected]": { background: "var(--tab-on)", color: "var(--ink)" },
  ".cm-completionDetail": { color: "var(--muted)", fontStyle: "normal", marginInlineStart: "12px" },
  ".cm-diagnostic": { fontFamily: "var(--font)", fontSize: "14px", padding: "10px 12px" },
  ".cm-diagnostic-error": { borderLeft: "4px solid #B4432E", background: "var(--bad-bg)" },
  ".cm-diagnostic-warning": { borderLeft: "4px solid #C27A12", background: "var(--warn-bg)" },
  ".cm-diagnosticAction": { background: "var(--on-bg)", color: "var(--on-fg)", borderRadius: "16px", padding: "4px 12px", border: 0, fontWeight: 600, marginInlineStart: "10px" },
  ".cm-lintRange-error": { backgroundImage: "none", textDecoration: "underline wavy #B4432E", textUnderlineOffset: "3px" },
  ".cm-panels": { background: "var(--bg)", color: "var(--ink)", borderColor: "var(--line)" },
  ".cm-panel.cm-search input, .cm-panel.cm-search button": { fontFamily: "var(--font)", borderRadius: "8px", border: "1px solid var(--line)", background: "var(--card)", color: "var(--ink)", padding: "4px 8px" },
});

const PIECES = {
  Automation: `- alias: "New automation"\n  description: ""\n  triggers:\n    - trigger: state\n      entity_id: \n  conditions: []\n  actions:\n    - action: \n      target:\n        entity_id: \n  mode: single\n`,
  Trigger: `- trigger: state\n  entity_id: \n  to: "on"\n`,
  Condition: `- condition: state\n  entity_id: \n  state: "on"\n`,
  Action: `- action: light.turn_on\n  target:\n    entity_id: \n`,
  Script: `new_script:\n  alias: "New script"\n  sequence:\n    - action: \n      target:\n        entity_id: \n  mode: single\n`,
  Note: `# `,
};

let entitiesCache = null;
async function entities() {
  if (!entitiesCache) entitiesCache = get("entities").then((r) => r.entities).catch(() => []);
  return entitiesCache;
}

function entityCompletion(ctx) {
  const word = ctx.matchBefore(/[a-z_]+\.[a-z0-9_]*/) || (ctx.matchBefore(/entity_id:\s*[a-z0-9_]*$/) ? ctx.matchBefore(/[a-z0-9_]*/) : null);
  if (!word || (word.from === word.to && !ctx.explicit)) return null;
  return entities().then((list) => ({
    from: word.from,
    options: list.filter((e) => e.id.startsWith(word.text) || e.id.includes(word.text)).slice(0, 80).map((e) => ({ label: e.id, detail: e.name, type: "variable", boost: e.id.startsWith(word.text) ? 1 : 0 })),
    validFor: /^[a-z0-9_.]*$/,
  }));
}

export function editorScreen(path) {
  const tablet = isTablet();
  const name = nameOf(path);
  const ext = name.toLowerCase().split(".").pop();
  const root = h("div", { class: "screen" });
  const st = { file: null, saved: "", problems: [], dirty: false, versions: [], readOnly: false };
  let view;
  const ro = new Compartment();
  const merge = new Compartment();

  const lintSource = linter(async (v) => {
    if (!["yaml", "yml", "json"].includes(ext)) return [];
    try {
      const r = await post("text/check", { name, content: v.state.doc.toString() });
      st.problems = r.problems;
      drawSide();
      return r.problems.filter((p) => p.line <= v.state.doc.lines).map((p) => {
        const line = v.state.doc.line(p.line);
        const from = Math.min(line.from + Math.max(0, p.col - 1), line.to);
        const actions = p.fix ? [{ name: t("Fix it"), apply: (view2) => applyFix(view2, p) }] : [];
        return { from, to: Math.max(from + 1, Math.min(line.to, from + (p.fix ? p.fix[0].length : line.to - from))), severity: p.level, message: t(p.message), actions };
      });
    } catch {
      return [];
    }
  }, { delay: 600 });

  function applyFix(v, p) {
    const line = v.state.doc.line(p.line);
    const i = line.text.indexOf(p.fix[0]);
    if (i < 0) return;
    v.dispatch({ changes: { from: line.from + i, to: line.from + i + p.fix[0].length, insert: p.fix[1] } });
    forceLinting(v);
  }

  const status = h("div", { class: "statusline" });
  const side = h("div", { style: { width: "300px", flexShrink: 0, display: "flex", flexDirection: "column", gap: "14px", overflow: "auto" } });
  const problemPill = h("button", { class: "btn", style: { height: "46px" } });
  const badge = h("span", { class: "badge", style: { visibility: "hidden" } }, t("Not saved yet"));

  function drawStatus() {
    if (!view) return;
    const pos = view.state.selection.main.head;
    const line = view.state.doc.lineAt(pos);
    const last = st.versions[0];
    status.replaceChildren(h("span", null, ext.toUpperCase()), h("span", null, t("2 spaces")), h("span", null, t("Line {l}, column {c}", { l: line.number, c: pos - line.from + 1 })),
      h("span", { style: { marginInlineStart: "auto" } }, last ? t("Last copy: {when}", { when: ago(last.at) }) + " · " : "", h("a", { href: "#", onclick: (e) => { e.preventDefault(); olderVersions(); } }, t("Older versions"))));
    badge.style.visibility = st.dirty ? "visible" : "hidden";
  }

  function drawSide() {
    const errs = st.problems.filter((p) => p.level === "error").length;
    const warns = st.problems.length - errs;
    problemPill.replaceChildren(icon(errs ? "warning" : "check", 18), errs === 1 ? t("1 problem") : errs ? t("{n} problems", { n: errs }) : warns === 1 ? t("1 note") : warns ? t("{n} notes", { n: warns }) : t("No problems"));
    problemPill.style.cssText = errs ? "height:46px;background:var(--bad-bg);color:var(--bad-fg);border-color:var(--bad-line)" : "height:46px;background:var(--ok-bg);color:var(--ok-fg);border-color:transparent";
    problemPill.onclick = () => (tablet ? null : sheet(() => [sheetTitle(t("Problems")), problemList()]));
    if (!tablet) return;
    const pieces = h("div", { class: "row-flex wrap", style: { gap: "8px" } }, Object.keys(PIECES).map((k) => h("button", { class: "piece", onclick: () => insertPiece(k), disabled: st.readOnly }, icon("plus", 14, 0), t(k))));
    side.replaceChildren(
      h("section", { class: "card", style: { gap: "10px" } }, h("h2", { class: "sub" }, t("Problems")), problemList()),
      ["yaml", "yml"].includes(ext) ? h("section", { class: "card", style: { gap: "10px" } }, h("h2", { class: "sub" }, t("Add a ready piece")), pieces,
        h("div", { class: "muted", style: { fontSize: "12px", lineHeight: "17px" } }, t("Each piece is added with the right spacing, ready to fill in."))) : null,
      h("section", { class: "card", style: { gap: "8px", fontSize: "13px", lineHeight: "18px" } }, h("h2", { class: "sub" }, t("Safe saving")),
        h("span", null, t("Save is checked first. If something is wrong, nothing is changed.")), h("span", { class: "muted" }, t("Undo works back to when you opened the file."))));
  }

  function problemList() {
    if (!st.problems.length) return h("div", { class: "problem ok" }, h("b", null, t("All good")), h("span", null, t("All lines line up correctly.")));
    return h("div", { style: { display: "flex", flexDirection: "column", gap: "8px" } }, st.problems.slice(0, 30).map((p) =>
      h("button", { class: "problem " + (p.level === "warning" ? "warn" : ""), onclick: () => jump(p.line) },
        h("b", null, t("Line {n}", { n: p.line })), h("span", { class: "grow" }, t(p.message)),
        p.fix ? h("span", { class: "btn sm dark", onclick: (e) => { e.stopPropagation(); applyFix(view, p); } }, t("Fix it")) : null)));
  }

  function jump(n) {
    const line = view.state.doc.line(Math.min(n, view.state.doc.lines));
    view.dispatch({ selection: { anchor: line.from }, scrollIntoView: true });
    view.focus();
  }

  function insertPiece(k) {
    const sel = view.state.selection.main;
    const line = view.state.doc.lineAt(sel.head);
    const indent = /^\s*/.exec(line.text)[0];
    const text = PIECES[k].split("\n").map((l, i) => (i === 0 || !l ? l : indent + l)).join("\n");
    const at = line.text.trim() ? line.to : line.from;
    view.dispatch({ changes: { from: at, insert: (line.text.trim() ? "\n" + indent : indent) + text }, selection: { anchor: at + (line.text.trim() ? 1 + indent.length : indent.length) + text.length } });
    view.focus();
  }

  function insertKey(k) {
    if (k === "Tab") return indentWithTab.run(view);
    if (k === "Enter") return view.dispatch(view.state.replaceSelection("\n" + /^\s*/.exec(view.state.doc.lineAt(view.state.selection.main.head).text)[0]));
    view.dispatch(view.state.replaceSelection(k === "{ }" ? "{}" : k === "[ ]" ? "[]" : k));
    view.focus();
  }

  function tidy() {
    let text = view.state.doc.toString();
    if (ext === "json") {
      try { text = JSON.stringify(JSON.parse(text), null, 2) + "\n"; } catch { return toast(t("Fix the JSON mistakes first."), { bad: true }); }
    } else text = text.replace(/\t/g, "  ").replace(/[ \t]+$/gm, "");
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
    toast(t("Spacing tidied."));
  }

  async function save(force = false) {
    if (st.readOnly) return;
    const content = view.state.doc.toString();
    try {
      const r = await guarded(() => post("text", { path, content, modified: st.file.modified, force }));
      st.file.modified = r.modified;
      st.saved = content;
      st.dirty = false;
      st.versions = (await get("text/versions", { path })).versions;
      drawStatus();
      toast(r.warnings?.length ? t("Saved, with {n} notes to look at.", { n: r.warnings.length }) : t("Saved."));
    } catch (e) {
      if (e.status === 422) {
        st.problems = e.details || [];
        drawSide();
        const a = await ask(t("There are mistakes"), t("Nothing was changed. Fix them first, or save anyway if you are sure."), [
          { label: t("Fix them"), value: "fix", cls: "primary" }, { label: t("Save anyway"), value: "force", cls: "danger" }]);
        if (a === "force") save(true);
        else if (st.problems[0]) jump(st.problems[0].line);
      } else if (e.status === 409) {
        const a = await ask(t("This file changed somewhere else"), t("Someone or something saved it after you opened it."), [
          { label: t("Keep mine (save over it)"), value: "mine", cls: "danger" }, { label: t("Load theirs (lose my changes)"), value: "theirs" }, { label: t("Cancel"), value: null }]);
        if (a === "mine") save(true);
        if (a === "theirs") load();
      } else fail(e);
    }
  }

  async function olderVersions() {
    try {
      const r = await get("text/versions", { path });
      sheet((close) => [
        sheetTitle(t("Older versions"), t("A copy is kept before every save")),
        r.versions.length ? r.versions.map((v) => h("div", { class: "row-flex" }, h("div", { class: "grow" }, h("div", { style: { fontWeight: 600 } }, new Date(v.at * 1000).toLocaleString(document.documentElement.lang)), h("div", { class: "muted", style: { fontSize: "13px" } }, ago(v.at))),
          btn(t("Compare"), async () => { close(); compareWith(v); }, "sm", "compare"))) : h("div", { class: "muted" }, t("No older copies yet. One is made each time you save.")),
      ]);
    } catch (e) { fail(e); }
  }

  async function compareWith(v) {
    const r = await get("text/version", { path, id: v.id });
    view.dispatch({ effects: merge.reconfigure(unifiedMergeView({ original: r.content, mergeControls: true, highlightChanges: true })) });
    toast(t("Showing changes since {when}. Use the arrows to take back a part.", { when: ago(v.at) }), { action: { label: t("Stop comparing"), run: () => view.dispatch({ effects: merge.reconfigure([]) }) }, ms: 15000 });
  }

  const tools = () => h("div", { class: "seg hide-kiosk", style: { gap: "2px" } },
    [[t("Undo"), "undo", () => { undo(view); view.focus(); }], [t("Redo"), "redo", () => { redo(view); view.focus(); }], [t("Find and replace"), "search", () => openSearchPanel(view)],
      [t("Tidy spacing"), "menu", tidy], [t("Compare with older copy"), "compare", olderVersions]].map(([l, ic, fn]) => ibtn(l, ic, fn, { class: "bare" })));

  async function load() {
    try {
      const f = await guarded(() => get("text", { path }));
      st.file = f;
      st.saved = f.content;
      st.readOnly = !f.can_edit;
      st.versions = (await get("text/versions", { path }).catch(() => ({ versions: [] }))).versions;
      build();
    } catch (e) {
      root.replaceChildren(h("div", { class: "empty", style: { height: "100%", justifyContent: "center" } }, h("div", { class: "big" }, icon("warning", 48, 0.3)), t(e.message), btn(t("Back"), () => history.back(), "primary")));
    }
  }

  function build() {
    const langExt = LANG[ext] ? [typeof LANG[ext] === "function" ? LANG[ext]() : LANG[ext]] : [];
    const state = EditorState.create({
      doc: st.file.content,
      extensions: [
        lineNumbers(), foldGutter(), highlightActiveLine(), highlightActiveLineGutter(), drawSelection(), history(), indentOnInput(), bracketMatching(), closeBrackets(),
        highlightSelectionMatches(), indentUnit.of("  "), EditorState.tabSize.of(2), syntaxHighlighting(roostHighlight), theme, ...langExt,
        lintGutter(), lintSource, autocompletion({ override: [entityCompletion], icons: false }),
        keymap.of([{ key: "Mod-s", run: () => { save(); return true; } }, ...completionKeymap, ...searchKeymap, ...historyKeymap, indentWithTab, ...defaultKeymap]),
        ro.of(EditorState.readOnly.of(st.readOnly)), merge.of([]),
        EditorView.lineWrapping,
        EditorView.contentAttributes.of({ "aria-label": t("Text of {name}", { name }), spellcheck: "false", autocapitalize: "off", autocorrect: "off" }),
        EditorView.updateListener.of((u) => {
          if (u.docChanged) st.dirty = u.state.doc.toString() !== st.saved;
          if (u.docChanged || u.selectionSet) drawStatus();
        }),
      ],
    });
    const codeWrap = h("div", { class: "code-wrap" });
    view = new EditorView({ state, parent: codeWrap });
    codeWrap.append(status);
    const title = h("div", { class: "grow", style: { display: "flex", flexDirection: "column", gap: "2px", minWidth: 0 } },
      h("div", { class: "row-flex wrap", style: { gap: "8px" } }, h("h1", { class: "title small", style: { fontSize: "22px", overflowWrap: "anywhere" } }, name), badge,
        st.readOnly ? h("span", { class: "badge" }, t("Look only")) : null),
      h("div", { class: "muted", style: { fontSize: "13px" } }, prettyPath(parentOf(path)) + " · " + t("a copy is kept before every save")));
    const yamlish = ["yaml", "yml", "json"].includes(ext);
    const head = tablet
      ? h("div", { class: "row-flex", style: { gap: "10px" } }, ibtn(t("Back to files"), "chevron-left", back, { tone: 0 }), title, tools(), yamlish ? problemPill : null,
          !st.readOnly ? btn(t("Save"), () => save(), "primary", "save") : null, ibtn(t("Full screen"), "expand", toggleFullscreen))
      : h("div", { style: { display: "flex", flexDirection: "column", gap: "10px" } },
          h("div", { class: "row-flex", style: { gap: "10px", alignItems: "flex-start" } }, ibtn(t("Back to files"), "chevron-left", back, { tone: 0 }), title, !st.readOnly ? btn(t("Save"), () => save(), "primary", "save") : null),
          h("div", { class: "row-flex wrap", style: { gap: "8px" } }, tools(), yamlish ? problemPill : null));
    const keys = h("div", { class: "keys hide-kiosk", "aria-label": t("Typing helpers") },
      ["Tab", "-", ":", '"', "'", "#", "{ }", "[ ]", "|", "Enter"].map((k) => h("button", { onmousedown: (e) => e.preventDefault(), onclick: () => insertKey(k) }, k)),
      !tablet && ["yaml", "yml"].includes(ext) ? h("button", { style: { fontFamily: "var(--font)" }, onclick: () => sheet((c) => [sheetTitle(t("Add a ready piece")), h("div", { class: "row-flex wrap", style: { gap: "8px" } }, Object.keys(PIECES).map((k) => h("button", { class: "piece", onclick: () => { c(); insertPiece(k); } }, icon("plus", 14, 0), t(k))))]) }, "+ " + t("Piece")) : null);
    root.replaceChildren(
      h("div", { class: "pad", style: tablet ? null : { paddingBottom: "10px" } }, head),
      h("div", { style: { display: "flex", gap: "16px", flexGrow: 1, minHeight: 0, padding: tablet ? "14px 28px" : "0 12px 10px" } }, codeWrap, tablet ? side : null),
      st.readOnly ? null : keys);
    drawSide();
    drawStatus();
    view.focus();
  }

  async function back() {
    if (st.dirty) {
      const a = await ask(t("Save your changes?"), t("You changed {name}.", { name }), [{ label: t("Save"), value: "save", cls: "primary" }, { label: t("Don't save"), value: "drop", cls: "danger" }, { label: t("Keep editing"), value: null }]);
      if (!a) return;
      if (a === "save") await save();
      if (st.dirty && a === "save") return;
    }
    go(`files/${parentOf(path)}`);
  }

  const beforeUnload = (e) => { if (st.dirty) { e.preventDefault(); e.returnValue = ""; } };
  window.addEventListener("beforeunload", beforeUnload);
  root.append(h("div", { class: "empty" }, t("Opening…")));
  load();
  return { el: root, cleanup: () => { window.removeEventListener("beforeunload", beforeUnload); try { view?.destroy(); } catch {} } };
}
