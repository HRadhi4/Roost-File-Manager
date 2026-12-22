// Two versions of a text file in one view: how it was in the backup, and how it is now.
import { get } from "../api.js";
import { t } from "../i18n.js";
import { h, btn, ibtn, icon } from "../ui.js";
import { S, nameOf, parentOf } from "../state.js";
import { goBack, backBtn, isTablet } from "../main.js";
import { guarded, fail, prettyPath } from "../actions.js";
import { pageMenu } from "../help.js";
import { EditorState } from "@codemirror/state";
import { EditorView, lineNumbers } from "@codemirror/view";
import { syntaxHighlighting } from "@codemirror/language";
import { unifiedMergeView, goToNextChunk, goToPreviousChunk } from "@codemirror/merge";
import { theme, roostHighlight, languageOf } from "./editor.js";

export function diffScreen(old, now) {
  const root = h("div", { class: "screen" });
  let view;
  const box = h("div", { class: "code-wrap" }, h("div", { class: "empty" }, t("Opening…")));
  const back = S.comparing?.old === old ? S.comparing.back : null;
  const restore = back ? btn(t("Bring it back"), async () => { try { if (await back()) goBack(); } catch (e) { fail(e); } }, "primary", "history") : null;
  const tablet = isTablet();
  const steps = h("div", { class: "seg", style: { gap: "2px" } }, ibtn(t("Previous change"), "chevron-up", () => view && goToPreviousChunk(view), { class: "bare" }), ibtn(t("Next change"), "chevron-down", () => view && goToNextChunk(view), { class: "bare" }));
  root.append(
    h("div", { class: "pad" }, h("div", { class: "row-flex head" }, backBtn(),
      h("div", { class: "grow ttl" }, h("h1", { class: "title small nm", title: nameOf(now), "data-name": nameOf(now) }, nameOf(now)), h("span", { class: "muted" }, prettyPath(parentOf(now)))),
      tablet ? [steps, restore] : null, pageMenu("diff")),
    h("div", { class: "row-flex wrap", style: { gap: "14px", fontSize: "13px", marginTop: "10px" } },
      h("span", { class: "dkey" }, h("i", { class: "was" }), t("In the backup")), h("span", { class: "dkey" }, h("i", { class: "is" }), t("Now")), h("div", { class: "grow" }), tablet ? null : steps),
    tablet || !restore ? null : h("div", { style: { marginTop: "4px", display: "grid" } }, restore)),
    h("div", { style: { display: "flex", flexGrow: 1, minHeight: 0, padding: tablet ? "14px 28px" : "0 12px 14px" } }, box));
  (async () => {
    const [a, b] = [await guarded(() => get("text", { path: old })), await guarded(() => get("text", { path: now }))];
    if (!a || !b) return goBack();
    box.replaceChildren();
    view = new EditorView({ parent: box, state: EditorState.create({ doc: b.content, extensions: [
      lineNumbers(), EditorView.lineWrapping, EditorState.readOnly.of(true), EditorView.editable.of(false), theme, syntaxHighlighting(roostHighlight), ...languageOf(nameOf(now)),
      unifiedMergeView({ original: a.content, mergeControls: false, highlightChanges: true, collapseUnchanged: { margin: 3, minSize: 8 } }),
    ] }) });
  })().catch((e) => box.replaceChildren(h("div", { class: "empty" }, icon("warning", 48, 0.3), t(e.message))));
  return { el: root, cleanup: () => view?.destroy() };
}
