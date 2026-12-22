// Everything with one tag, wherever it is kept.
import { get } from "../api.js";
import { t } from "../i18n.js";
import { h, swap } from "../ui.js";
import { S } from "../state.js";
import { go, tabbar, isTablet, backBtn } from "../main.js";
import { openEntry, fail } from "../actions.js";
import { fileList, sortEntries } from "./browse.js";
import { pageMenu } from "../help.js";
import { dot, editTag, deleteTag } from "../tags.js";

export function tagScreen(id) {
  const tag = S.tags.tags.find((x) => x.id === id);
  const root = h("div", { class: "screen" });
  if (!tag) { queueMicrotask(() => go("files", { replace: true })); return { el: root }; }
  const ctrl = new AbortController();
  const draw = (items) => swap(root,
    h("div", { class: "pad" }, h("div", { class: "row-flex head" }, backBtn(),
      h("div", { class: "grow ttl" }, h("h1", { class: "title small", style: { display: "flex", alignItems: "center", gap: "10px" } }, dot(tag.color, 16), tag.name),
        h("div", { class: "muted" }, items === null ? t("Looking…") : t("{n} items", { n: items.length }))),
      pageMenu("tag", [
        { label: t("Change name or colour"), icon: "pencil", run: () => editTag(tag) },
        { label: t("Delete this tag"), icon: "bin", run: () => deleteTag(tag) },
      ]))),
    items === null ? h("div", { class: "empty" }, t("Looking…"))
      : !items.length ? h("div", { class: "empty" }, t("Nothing has this tag yet. Press and hold a file, then More › Tags."))
      : h("div", { class: "scroll", style: { padding: isTablet() ? "0 28px 120px" : "0 0 110px" } },
        fileList(sortEntries(items), { onOpen: (e) => openEntry(e), onSelect: (e) => import("../actions.js").then((a) => a.moreSheet(e, "")), selected: new Set(), grid: isTablet() && (S.prefs.tablet_view || "grid") === "grid", dir: "", dragGroup: null })),
    tabbar("files"));
  draw(null);
  get(`tags/${id}`, null, { signal: ctrl.signal }).then((r) => draw(r.items)).catch(fail);
  return { el: root, cleanup: () => ctrl.abort() };
}
