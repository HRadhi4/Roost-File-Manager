// The easy code editor (the Editor mockup).
import { get, post } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, ibtn, btn, sheet, sheetTitle, toast, ask, ago } from "../ui.js";
import { S, nameOf, parentOf } from "../state.js";
import { go, goBack, isTablet } from "../main.js";
import { pageMenu } from "../help.js";
import { guarded, fail, prettyPath, isPeek, again, download } from "../actions.js";

import { EditorState, Compartment } from "@codemirror/state";
import { EditorView, keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter, drawSelection, rectangularSelection, crosshairCursor, highlightTrailingWhitespace } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab, undo, redo, undoDepth, redoDepth, selectLine, cursorCharLeft, cursorCharRight } from "@codemirror/commands";
import { indentUnit, syntaxHighlighting, HighlightStyle, bracketMatching, foldGutter, indentOnInput, StreamLanguage } from "@codemirror/language";
import { searchKeymap, openSearchPanel, highlightSelectionMatches, gotoLine } from "@codemirror/search";
import { linter, lintGutter, forceLinting, nextDiagnostic, previousDiagnostic } from "@codemirror/lint";
import { indentationMarkers } from "@replit/codemirror-indentation-markers";
import { lensField, setLens, selectMore, selectionBarField, unknownDevices, deviceHover, actionCompletion } from "./editor-help.js";
import { autocompletion, completionKeymap, closeBrackets } from "@codemirror/autocomplete";
import { jinjaMarks, tapInfo, haCompletion, secretCompletion, missingSecrets, outline, reloadLabel, haTheme, loadActionInfo } from "./editor-ha.js";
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

/** The colours for a file, by its ending. */
export const languageOf = (name) => { const l = LANG[name.split(".").pop().toLowerCase()]; return l ? [l()] : []; };

export const roostHighlight = HighlightStyle.define([
  { tag: [tags.propertyName, tags.definition(tags.propertyName), tags.keyword], color: "var(--hl-key)" },
  { tag: [tags.string, tags.special(tags.string)], color: "var(--hl-str)" },
  { tag: [tags.number, tags.bool, tags.null, tags.atom, tags.literal, tags.variableName, tags.content, tags.attributeValue], color: "var(--hl-val)" },
  { tag: [tags.comment, tags.lineComment], color: "var(--muted)", fontStyle: "italic" },
  { tag: [tags.punctuation, tags.separator, tags.bracket], color: "#776F62" },
  { tag: [tags.typeName, tags.tagName, tags.className], color: "var(--hl-key)" },
  { tag: tags.meta, color: "var(--k-sound)" },
]);

export const theme = EditorView.theme({
  "&": { backgroundColor: "var(--card)", color: "var(--ink)", height: "100%" },
  ".cm-content": { caretColor: "#C27A12", padding: "16px 0" },
  ".cm-cursor": { borderLeftColor: "#C27A12", borderLeftWidth: "2px" },
  ".cm-gutters": { backgroundColor: "var(--card)", color: "#776F62", border: "none" },
  ".cm-activeLine": { backgroundColor: "color-mix(in srgb, var(--hi) 60%, transparent)" },
  // While something is selected, the line highlight steps aside so the whole selection shows.
  "&.cm-has-sel .cm-activeLine": { backgroundColor: "transparent" },
  ".cm-selectionMatch": { backgroundColor: "var(--sel-match)", borderRadius: "3px" },
  ".cm-activeLineGutter": { backgroundColor: "var(--hi)" },
  ".cm-lineNumbers .cm-gutterElement": { padding: "0 14px 0 10px", minWidth: "40px" },
  ".cm-selectionBackground, &.cm-focused .cm-selectionBackground, .cm-content ::selection": { backgroundColor: "var(--sel) !important" },
  ".cm-selectionLayer .cm-selectionBackground": { borderRadius: "3px" },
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
  // A problem written at the end of its line, so you see it without looking anywhere else.
  ".cm-lens": { fontFamily: "var(--font)", fontSize: "12.5px", marginInlineStart: "18px", padding: "1px 8px", borderRadius: "8px", whiteSpace: "pre-wrap" },
  ".cm-lens-error": { color: "var(--bad-fg)", background: "var(--bad-bg)" },
  ".cm-lens-warning": { color: "var(--k-folder)", background: "var(--warn-bg)" },
  ".cm-trailingSpace": { backgroundColor: "rgba(180,67,46,0.25)" },
  ".cm-tooltip.cm-tooltip-hover, .cm-tooltip:has(.cm-selbar)": { borderRadius: "14px" },
  ".cm-selbar": { display: "flex", gap: "2px", padding: "4px", background: "var(--on-bg)", color: "var(--on-fg)", borderRadius: "14px", flexWrap: "wrap", maxWidth: "min(92vw, 560px)" },
  ".cm-selbtn": { display: "flex", alignItems: "center", gap: "6px", border: 0, background: "transparent", color: "inherit", padding: "8px 10px", borderRadius: "10px", fontFamily: "var(--font)", fontSize: "13px", fontWeight: 600, cursor: "pointer" },
  ".cm-selbtn:hover": { background: "rgba(255,255,255,0.12)" },
  ".cm-devinfo": { display: "flex", flexDirection: "column", gap: "2px", padding: "10px 12px", fontFamily: "var(--font)", fontSize: "13px" },
  ".cm-devinfo .st": { color: "var(--k-zip)", fontWeight: 600 },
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

// Every device and action Home Assistant knows, for the checks and suggestions (kept while the App is open).
let knownCache = null;
let known = null;
function loadKnown() {
  if (!knownCache) knownCache = get("entities", { all: "true" }).then((r) => (known = { entities: r.entities || [], services: r.services || [] })).catch(() => (known = { entities: [], services: [] }));
  return knownCache;
}
const getKnown = () => known;

let entitiesCache = null;
async function entities() {
  if (!entitiesCache) entitiesCache = get("entities").then((r) => r.entities).catch(() => []);
  return entitiesCache;
}

function entityCompletion(ctx) {
  // After "action:" the action names are suggested instead (see actionCompletion).
  const lineStart = ctx.state.doc.lineAt(ctx.pos).from;
  if (/\b(action|service)\s*:\s*[a-z_.0-9]*$/.test(ctx.state.sliceDoc(lineStart, ctx.pos))) return null;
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
    if (st.file?.cut || !["yaml", "yml", "json"].includes(ext)) return [];
    try {
      const text = v.state.doc.toString();
      const r = await post("text/check", { name, content: text });
      // Devices and actions that Home Assistant doesn't have (YAML only).
      if (["yaml", "yml"].includes(ext)) await loadKnown();
      const extra = ["yaml", "yml"].includes(ext) ? unknownDevices(text, known).map((d) => ({
        line: d.line, col: d.col, level: "warning", fix: d.fix, name: d.name,
        message: d.kind === "action"
          ? (d.fix ? t("Home Assistant has no action called {name}. Did you mean {fix}?", { name: d.name, fix: d.fix[1] }) : t("Home Assistant has no action called {name}.", { name: d.name }))
          : (d.fix ? t("There's no device called {name}. Did you mean {fix}?", { name: d.name, fix: d.fix[1] }) : t("There's no device called {name}.", { name: d.name })),
      })) : [];
      if (["yaml", "yml"].includes(ext) && path.startsWith("config/")) extra.push(...(await missingSecrets(text)));
      // The server also checks device names: keep one message per device, the one that suggests the right name.
      const server = r.problems.filter((p) => !extra.some((d) => d.name && d.line === p.line && p.message.includes(d.name)));
      r.problems = [...server, ...extra].sort((a, b) => a.line - b.line);
      st.problems = r.problems;
      drawSide();
      v.dispatch({ effects: setLens.of(r.problems.map((p) => ({ line: p.line, level: p.level, text: t(p.message) }))) });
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
  const problemPill = h("button", { class: "btn" });
  const badge = h("span", { class: "badge", hidden: true }, t("Not saved yet"));

  function drawStatus() {
    if (!view) return;
    const pos = view.state.selection.main.head;
    const line = view.state.doc.lineAt(pos);
    const last = st.versions[0];
    status.replaceChildren(h("span", null, ext.toUpperCase()), h("span", null, t("2 spaces")), h("span", null, t("Line {l}, column {c}", { l: line.number, c: pos - line.from + 1 })),
      h("span", { style: { marginInlineStart: "auto" } }, last ? t("Last copy: {when}", { when: ago(last.at) }) + " · " : "", h("a", { href: "#", onclick: (e) => { e.preventDefault(); olderVersions(); } }, t("Older versions"))));
    badge.hidden = !st.dirty;
  }

  function drawSide() {
    const errs = st.problems.filter((p) => p.level === "error").length;
    const warns = st.problems.length - errs;
    problemPill.replaceChildren(icon(errs || warns ? "warning" : "check", 18), errs === 1 ? t("1 problem") : errs ? t("{n} problems", { n: errs }) : warns === 1 ? t("1 note") : warns ? t("{n} notes", { n: warns }) : t("No problems"));
    problemPill.style.cssText = errs ? "background:var(--bad-bg);color:var(--bad-fg);border-color:var(--bad-line)"
      : warns ? "background:var(--warn-bg);color:var(--k-folder);border-color:transparent"
      : "background:var(--ok-bg);color:var(--ok-fg);border-color:transparent";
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
    view.dispatch({ changes: { from: at, insert: (line.text.trim() ? "\n" + indent : indent) + text }, selection: { anchor: at + (line.text.trim() ? 1 + indent.length : indent.length) + text.length }, scrollIntoView: true });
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
      const reload = haTools ? reloadLabel(path) : null;
      toast(r.warnings?.length ? t("Saved, with {n} notes to look at.", { n: r.warnings.length }) : t("Saved."), reload ? { action: { label: reload, run: reloadNow }, ms: 8000 } : undefined);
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
        if (a === "theirs") { if (st.file.server) { st.dirty = false; again(st.file.server, "edit"); } else load(); }
      } else fail(e);
    }
  }

  // ---- Home Assistant tools (admins, files in the Home Assistant folder) ----
  const haTools = S.me.user.admin && path.startsWith("config/") && ["yaml", "yml"].includes(ext);
  const yamlAny = ["yaml", "yml"].includes(ext);
  async function saveFirst() {
    if (!st.dirty) return true;
    await save();
    return !st.dirty;
  }
  async function haCheck() {
    if (!(await saveFirst())) return;
    sheet((close) => {
      const body = h("div", { class: "empty", style: { padding: "20px 0" } }, t("Home Assistant is checking everything…"));
      post("editor/ha-check", {}).then((r) => {
        if (r.valid) {
          body.replaceWith(h("div", { class: "row-flex", style: { gap: "12px", padding: "8px 0" } }, h("span", { class: "tile k-zip", style: { width: "44px", height: "44px" } }, icon("check", 22, 0.3)),
            h("div", { class: "grow" }, h("div", { style: { fontWeight: 600, fontSize: "16px" } }, t("All good")), h("div", { class: "muted", style: { fontSize: "14px" } }, t("Home Assistant can restart safely.")))));
          return;
        }
        // Home Assistant's own words, with a jump to the line when it points into this file.
        const text = String(r.errors || "");
        const here = new RegExp(`${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}, line (\\d+)`).exec(text);
        body.replaceWith(h("div", { style: { display: "flex", flexDirection: "column", gap: "12px" } },
          h("div", { style: { fontWeight: 600, fontSize: "16px", color: "var(--bad-fg)" } }, t("Don't restart yet: Home Assistant found a mistake")),
          h("pre", { class: "hacheck" }, text),
          here ? btn(t("Go to line {n}", { n: here[1] }), () => { close(); jump(+here[1]); }, "primary") : null));
      }).catch((e) => body.replaceWith(h("div", { class: "muted" }, t(e.message))));
      return [sheetTitle(t("Check with Home Assistant")), body];
    });
  }
  async function reloadNow() {
    if (!(await saveFirst())) return;
    try {
      await post("editor/reload", { path });
      toast(t("Done. Home Assistant is using the new version."));
    } catch (e) { fail(e); }
  }
  function tryTemplate() {
    // Start from the selected text, or the template on the cursor's line.
    const sel = view.state.sliceDoc(view.state.selection.main.from, view.state.selection.main.to);
    const lineText = view.state.doc.lineAt(view.state.selection.main.head).text;
    const m = /(\{\{.*\}\}|\{%.*%\})/.exec(lineText);
    const input = h("textarea", { class: "tpl-in", rows: 5, spellcheck: "false", "aria-label": t("Template") });
    input.value = sel || (m ? m[1] : "{{ states('sun.sun') }}");
    const out = h("pre", { class: "tpl-out" });
    let timer = 0;
    const run = () => post("editor/template", { template: input.value }).then((r) => {
      out.classList.toggle("bad", !!r.error);
      out.textContent = r.error ? r.error : r.result === "" ? t("(empty)") : r.result;
    }).catch((e) => { out.classList.add("bad"); out.textContent = t(e.message); });
    input.oninput = () => { clearTimeout(timer); timer = setTimeout(run, 400); };
    run();
    sheet(() => [sheetTitle(t("Try a template")), input, h("div", { style: { fontSize: "13px", fontWeight: 600 } }, t("Right now it gives")), out]);
    setTimeout(() => input.focus({ preventScroll: true }), 50);
  }
  function jumpList() {
    const list = outline(view.state.doc.toString());
    if (!list.length) return toast(t("Nothing to list in this file."));
    const q = h("input", { type: "search", placeholder: t("Search by name"), "aria-label": t("Search by name") });
    const box = h("div", { style: { display: "flex", flexDirection: "column" } });
    const draw = (close) => box.replaceChildren(...list.filter((x) => !q.value || x.label.toLowerCase().includes(q.value.toLowerCase())).slice(0, 300).map((x) =>
      h("button", { class: "frow", style: { paddingInline: "4px" }, onclick: () => { close(); jump(x.line); } },
        h("div", { class: "grow", style: { minWidth: 0 } }, h("span", { class: "cut", "data-name": x.label, style: { fontWeight: 600, fontSize: "15px" } }, x.label), x.sub ? h("div", { class: "muted", style: { fontSize: "13px" } }, x.sub) : null),
        h("span", { class: "muted", style: { fontSize: "13px", whiteSpace: "nowrap" } }, t("Line {n}", { n: x.line })))));
    sheet((close) => { q.oninput = () => draw(close); draw(close); return [sheetTitle(t("Jump to"), t("{n} in this file", { n: list.length })), list.length > 8 ? q : null, box]; });
  }
  const haMenu = () => [
    haTools && { label: t("Check with Home Assistant"), icon: "check", run: haCheck },
    haTools && reloadLabel(path) && { label: reloadLabel(path), icon: "refresh", run: reloadNow },
    S.me.user.admin && yamlAny && { label: t("Try a template"), icon: "text", run: tryTemplate },
    yamlAny && { label: t("Jump to…"), icon: "layers", run: jumpList },
  ].filter(Boolean);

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

  const extraTools = () => [[t("Go to line"), "arrow-right", () => gotoLine(view)], [t("Tidy spacing"), "menu", tidy], [t("Compare with older copy"), "compare", olderVersions],
    ...(["csv", "tsv"].includes(ext) ? [[t("Show as a table"), "grid", toView]] : ["md", "markdown"].includes(ext) ? [[t("Show as a page"), "eye", toView]] : [])];
  const toView = () => leave(() => go(`view/${path}`, { replace: true }));
  const tools = () => h("div", { class: "seg hide-kiosk", style: { gap: "2px" } },
    [[t("Undo"), "undo", () => { undo(view); view.focus(); }], [t("Redo"), "redo", () => { redo(view); view.focus(); }], [t("Find and replace"), "search", () => openSearchPanel(view)],
      [t("Select more"), "expand", () => selectMore(view)], ...extraTools()].map(([l, ic, fn]) => ibtn(l, ic, fn, { class: "bare" })));
  // Jump between problems, like F8 in VS Code.
  const problemNav = () => h("div", { class: "seg", style: { gap: "2px" } },
    ibtn(t("Previous problem"), "chevron-up", () => { previousDiagnostic(view); view.focus(); }, { class: "bare" }),
    ibtn(t("Next problem"), "chevron-down", () => { nextDiagnostic(view); view.focus(); }, { class: "bare" }));

  async function load() {
    try {
      const f = await guarded(() => get("text", { path }));
      st.file = f;
      st.saved = f.content;
      st.readOnly = !f.can_edit;
      st.versions = (await get("text/versions", { path }).catch(() => ({ versions: [] }))).versions;
      build();
    } catch (e) {
      root.replaceChildren(h("div", { class: "empty", style: { height: "100%", justifyContent: "center" } }, h("div", { class: "big" }, icon("warning", 48, 0.3)), t(e.message),
        h("div", { class: "row-flex", style: { gap: "10px" } }, btn(t("Back"), goBack, "primary"), btn(t("Download"), () => download(path), "", "download"))));
    }
  }

  function build() {
    const langExt = LANG[ext] ? [typeof LANG[ext] === "function" ? LANG[ext]() : LANG[ext]] : [];
    const state = EditorState.create({
      doc: st.file.content,
      extensions: [
        lineNumbers(), foldGutter(), highlightActiveLine(), highlightActiveLineGutter(), drawSelection(), history(), indentOnInput(), bracketMatching(), closeBrackets(),
        // Like VS Code: several cursors (Alt+click, Ctrl+D), box selection (Alt+drag), guides for each level of indentation,
        // spaces left at line ends shown in red, problems on their own line, and a small bar over chosen text.
        EditorState.allowMultipleSelections.of(true), EditorView.editorAttributes.compute(["selection"], (s) => ({ class: s.selection.ranges.some((r) => !r.empty) ? "cm-has-sel" : "" })), rectangularSelection(), crosshairCursor(), highlightTrailingWhitespace(),
        indentationMarkers({ thickness: 1, colors: { light: "#E2DACB", dark: "#3A352E", activeLight: "#C9A35A", activeDark: "#8A6A2C" } }),
        lensField, selectionBarField, ...(matchMedia("(pointer: coarse)").matches ? [] : [deviceHover(getKnown)]), tapInfo(getKnown, path, matchMedia("(pointer: coarse)").matches), jinjaMarks, haTheme,
        highlightSelectionMatches(), indentUnit.of("  "), EditorState.tabSize.of(2), syntaxHighlighting(roostHighlight), theme, ...langExt,
        lintGutter(), lintSource, autocompletion({ override: [actionCompletion(getKnown), haCompletion, secretCompletion, entityCompletion], icons: false }),
        keymap.of([{ key: "Mod-s", run: () => { save(); return true; } },
          { key: "Mod-l", run: selectLine }, { key: "Mod-g", run: gotoLine }, { key: "F8", run: nextDiagnostic }, { key: "Shift-F8", run: previousDiagnostic },
          { key: "Shift-Alt-ArrowRight", run: (v) => selectMore(v) }, ...completionKeymap, ...searchKeymap, ...historyKeymap, indentWithTab, ...defaultKeymap]),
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
    const subLine = () => h("div", { class: "muted", style: { fontSize: "13px" } }, st.file.server?.name || prettyPath(parentOf(path)));
    const narrow = !(tablet && window.innerWidth >= 900);
    const badges = [badge, st.readOnly ? h("span", { class: "badge" }, st.file.cut ? t("First part only") : t("Look only")) : null];
    const title = h("div", { class: "grow ttl" },
      h("div", { class: "row-flex", style: { gap: "8px", minWidth: 0 } }, h("h1", { class: "title small nm", title: name, "data-name": name, style: { flex: "1 1 0", minWidth: 0 } }, name), narrow ? null : badges),
      // On a phone the line under the name gets the full width (below), so it isn't squeezed.
      narrow ? null : subLine());
    const yamlish = ["yaml", "yml", "json"].includes(ext);
    const roomy = window.innerWidth >= 1180;
    // Narrow tablets (under 900 px) use the two-line top of a phone, so nothing in it gets squeezed.
    const head = !narrow
      ? h("div", { class: "row-flex head" }, ibtn(t("Back to files"), "arrow-left", back, { class: "bare" }), title, tools(), yamlish ? problemPill : null, yamlish ? problemNav() : null,
          // Wide screens get Jump to, Check and Reload as buttons; narrower tablets keep them in the ⋮ menu.
          roomy && yamlAny ? ibtn(t("Jump to…"), "layers", jumpList, { class: "bare" }) : null,
          roomy && haTools ? ibtn(t("Check with Home Assistant"), "check", haCheck) : null,
          roomy && haTools && reloadLabel(path) ? ibtn(reloadLabel(path), "refresh", reloadNow) : null,
          !st.readOnly ? btn(t("Save"), () => save(), "primary", "save") : null, pageMenu("editor", roomy ? haMenu().filter((x) => x.icon === "text") : haMenu()))
      : h("div", { style: { display: "flex", flexDirection: "column", gap: "10px" } },
          h("div", { class: "row-flex head" }, ibtn(t("Back to files"), "arrow-left", back, { class: "bare" }), title, !st.readOnly ? ibtn(t("Save"), "save", () => save(), { class: "primary" }) : null, pageMenu("editor", haMenu())),
          h("div", { class: "row-flex", style: { gap: "8px", marginTop: "-6px", minHeight: "24px" } }, subLine(), badges),
          h("div", { class: "row-flex wrap toolrow", style: { gap: "8px" } }, tools(), yamlish ? problemPill : null, yamlish ? problemNav() : null));
    const keys = h("div", { class: "keys hide-kiosk", "aria-label": t("Typing helpers") },
      // Pressing these keeps the phone's keyboard open (the button never takes the focus).
      [["←", () => { cursorCharLeft(view); view.focus(); }], ["→", () => { cursorCharRight(view); view.focus(); }], [t("Select"), () => selectMore(view)]]
        .map(([k, fn]) => h("button", { class: "nav", onpointerdown: (e) => e.preventDefault(), onmousedown: (e) => e.preventDefault(), onclick: fn }, k)),
      ["Tab", "-", ":", '"', "'", "#", "{ }", "[ ]", "|", "Enter"].map((k) => h("button", { onpointerdown: (e) => e.preventDefault(), onmousedown: (e) => e.preventDefault(), onclick: () => insertKey(k) }, k)),
      !tablet && ["yaml", "yml"].includes(ext) ? h("button", { style: { fontFamily: "var(--font)" }, onclick: () => sheet((c) => [sheetTitle(t("Add a ready piece")), h("div", { class: "row-flex wrap", style: { gap: "8px" } }, Object.keys(PIECES).map((k) => h("button", { class: "piece", onclick: () => { c(); insertPiece(k); } }, icon("plus", 14, 0), t(k))))]) }, "+ " + t("Piece")) : null);
    root.replaceChildren(
      h("div", { class: "pad", style: tablet ? null : { paddingBottom: "10px" } }, head),
      h("div", { style: { display: "flex", gap: "16px", flexGrow: 1, minHeight: 0, padding: tablet ? "14px 28px" : "0 12px 10px" } }, codeWrap, tablet ? side : null),
      st.readOnly ? null : keys);
    drawSide();
    drawStatus();
    view.focus();
  }

  const back = () => leave(goBack);
  async function leave(then) {
    if (st.dirty) {
      const a = await ask(t("Save your changes?"), t("You changed {name}.", { name }), [{ label: t("Save"), value: "save", cls: "primary" }, { label: t("Don't save"), value: "drop", cls: "danger" }, { label: t("Keep editing"), value: null }]);
      if (!a) return;
      if (a === "save") await save();
      if (st.dirty && a === "save") return;
    }
    then();
  }

  const beforeUnload = (e) => { if (st.dirty) { e.preventDefault(); e.returnValue = ""; } };
  window.addEventListener("beforeunload", beforeUnload);
  root.append(h("div", { class: "empty" }, t("Opening…")));
  if (["yaml", "yml"].includes(ext)) { loadKnown(); loadActionInfo(); }
  load();
  return { el: root, cleanup: () => { window.removeEventListener("beforeunload", beforeUnload); try { view?.destroy(); } catch {} } };
}
