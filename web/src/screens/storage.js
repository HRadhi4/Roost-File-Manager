// Storage map (the Storage mockup): what fills the drive, the biggest files, and copies of the same file.
import { get, post } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, ibtn, chip, btn, tile, bytes, sheet, sheetTitle } from "../ui.js";
import { S, rootLabel } from "../state.js";
import { tabbar, go } from "../main.js";
import { openEntry, fail, prettyPath, deletePaths } from "../actions.js";
import { track } from "../jobs.js";

const COLORS = ["zip", "image", "video", "folder", "code", "sound", "drawing", "file"];

export function storageScreen(rootId) {
  const id = rootId || S.me.roots[0]?.id;
  const root = h("div", { class: "screen" });
  let data = null;
  const draw = () => {
    const blocks = h("div", { class: "tmap" });
    if (data) {
      const groups = data.groups.slice(0, 6);
      const big = groups[0];
      const rest = groups.slice(1);
      const block = (g, i, flex) => h("button", { class: `tblock k-${COLORS[i % COLORS.length]}`, style: { flex: `${flex} 1 0` }, onclick: () => go(`files/${g.path}`) },
        icon("folder", 20, 0.3), h("div", { style: { display: "flex", flexDirection: "column" } }, h("span", { class: "n" }, g.name === "(files here)" ? t("Files here") : g.name), h("span", { class: "s" }, bytes(g.size))));
      const free = h("div", { class: "tfree", style: { flex: `${Math.max(1, data.free)} 1 0` } }, h("span", { style: { fontSize: "14px", fontWeight: 600 } }, t("Free")), h("span", { class: "muted", style: { fontSize: "12px" } }, bytes(data.free)));
      if (big) {
        const col = h("div", { style: { flex: "6 1 0", display: "flex", flexDirection: "column", gap: "6px", minWidth: 0 } }, free);
        for (let i = 0; i < rest.length; i += 2) {
          col.append(h("div", { style: { flex: `${rest[i].size + (rest[i + 1]?.size || 0)} 1 0`, display: "flex", gap: "6px", minHeight: "40px" } },
            block(rest[i], i + 1, rest[i].size), rest[i + 1] ? block(rest[i + 1], i + 2, rest[i + 1].size) : null));
        }
        blocks.append(block(big, 0, 5), col);
      } else blocks.append(free);
    }
    root.replaceChildren(
      h("div", { class: "pad" },
        h("div", { class: "row-flex" }, ibtn(t("Back"), "chevron-left", () => history.back(), { tone: 0 }),
          h("div", { class: "grow" }, h("h1", { class: "title small" }, t("Storage map")), h("span", { class: "muted", style: { fontSize: "13px" } }, data ? `${rootLabel(id)} · ${bytes(data.total)}` : rootLabel(id)))),
        h("div", { class: "chips" }, S.me.roots.map((r) => chip(t(r.label), r.id === id, () => go(`storage/${r.id}`))))),
      h("div", { class: "scroll", style: { padding: "14px 20px 110px", display: "flex", flexDirection: "column", gap: "14px" } },
        data ? blocks : h("div", { class: "empty" }, t("Measuring…")),
        data ? h("div", null, h("h2", { class: "sub" }, t("Biggest files")),
          h("div", { class: "rows", style: { margin: "0 -20px" } }, data.biggest.slice(0, 8).map((f) => h("div", { class: "frow", onclick: () => openEntry({ ...f, dir: false }) }, tile(f.kind),
            h("div", { class: "grow" }, h("div", { class: "name" }, f.name), h("div", { class: "meta" }, prettyPath(f.where))), h("span", { style: { fontSize: "14px", fontWeight: 600 } }, bytes(f.size)))))) : null,
        h("section", { class: "card", style: { padding: "14px" } }, h("div", { class: "row-flex", style: { gap: "12px" } },
          h("div", { class: "tile k-folder" }, icon("copy", 22)),
          h("div", { class: "grow" }, h("div", { style: { fontSize: "15px", fontWeight: 600 } }, t("Copies of the same file")), h("div", { class: "muted", style: { fontSize: "13px" } }, t("Find files saved more than once"))),
          btn(t("Look"), findCopies, "sm")))),
      tabbar("files"));
  };
  const findCopies = () => post("duplicates", { root: id }).then((r) => track(r.job, { onDone: showCopies, doneMsg: t("Finished looking for copies.") })).catch(fail);
  const showCopies = (res) =>
    sheet(() => [
      sheetTitle(t("{size} in copies", { size: bytes(res.wasted) }), t("{n} files are saved more than once", { n: res.files })),
      res.groups.length ? res.groups.slice(0, 50).map((g) => h("div", { class: "card", style: { padding: "12px", gap: "6px" } },
        h("div", { style: { fontWeight: 600, fontSize: "14px" } }, bytes(g.size) + " × " + g.paths.length),
        g.paths.map((p, i) => h("div", { class: "row-flex", style: { fontSize: "13px" } }, h("span", { class: "grow", style: { overflowWrap: "anywhere" } }, prettyPath(p)),
          i > 0 ? btn(t("Delete"), () => deletePaths([p]), "sm danger") : h("span", { class: "badge" }, t("Keep")))))) : h("div", { class: "empty" }, t("No copies found.")),
    ]);
  draw();
  get("storage", { root: id }).then((d) => { data = d; draw(); }).catch(fail);
  return { el: root };
}
