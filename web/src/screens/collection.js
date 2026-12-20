// Collections: every photo, video, song, document, archive or drawing across your folders, newest first.
import { get } from "../api.js";
import { t } from "../i18n.js";
import { h, ibtn, swap } from "../ui.js";
import { go, tabbar, isTablet } from "../main.js";
import { openEntry, fail } from "../actions.js";
import { fileList } from "./browse.js";

/** [id, name, icon, tile colour] — the order they show on the Files home. */
export const COLLECTIONS = [
  ["photos", "Photos", "image", "image"],
  ["videos", "Videos", "file-video", "video"],
  ["music", "Music", "file-sound", "sound"],
  ["documents", "Documents", "file", "file"],
  ["archives", "Archives", "file-zip", "zip"],
  ["drawings", "Drawings", "file-drawing", "drawing"],
];

// Each collection's last answer, so going back to it shows it at once while it refreshes.
const seen = new Map();

export function collectionScreen(kind) {
  const tablet = isTablet();
  const info = COLLECTIONS.find((c) => c[0] === kind);
  const root = h("div", { class: "screen" });
  const st = seen.get(kind) || { items: null, total: 0, truncated: false };
  const grid = kind === "photos" || kind === "videos";

  function draw() {
    const count = st.items === null ? t("Looking…")
      : st.truncated ? t("The newest {n}", { n: st.items.length })
      : st.total === 1 ? t("1 file") : t("{n} files", { n: st.total });
    let body;
    if (st.items === null) body = h("div", { class: "empty" }, t("Looking through your folders…"));
    else if (!st.items.length) body = h("div", { class: "empty" }, t("None found in the folders you can open."));
    else {
      body = h("div", { class: "scroll", style: { padding: tablet ? "0 28px 120px" : "0 20px 110px" } },
        fileList(st.items, { onOpen: (e) => openEntry(e), onSelect: () => {}, selected: new Set(), grid, dir: "", dragGroup: null }));
    }
    swap(root,
      h("div", { class: "pad" },
        h("div", { class: "row-flex", style: { gap: "10px" } },
          ibtn(t("Back"), "arrow-left", () => (history.length > 1 ? history.back() : go("files")), { class: "bare" }),
          h("div", { class: "grow", style: { display: "flex", flexDirection: "column", gap: "2px" } },
            h("h1", { class: "title small" }, t(info ? info[1] : "Files")), h("div", { class: "muted", style: { fontSize: "13px" } }, count)))),
      body, tabbar("files"));
  }

  if (!info) {
    go("files");
    return { el: root };
  }
  draw();
  const ctrl = new AbortController();
  get("collection", { kind }, { signal: ctrl.signal })
    .then((r) => { const same = st.items && JSON.stringify(st.items) === JSON.stringify(r.items) && st.total === r.total; Object.assign(st, { items: r.items, total: r.total, truncated: r.truncated }); seen.set(kind, { ...st }); if (!same) draw(); })
    .catch((e) => { if (st.items === null) { st.items = []; draw(); } fail(e); });
  return { el: root, cleanup: () => ctrl.abort() };
}

