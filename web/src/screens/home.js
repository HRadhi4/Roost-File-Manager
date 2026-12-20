// The Files home: places, favourites, recent files and storage (the Favourites mockup).
import { get } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, ibtn, chip, tile, bytes, ago } from "../ui.js";
import { S, rootLabel } from "../state.js";
import { go, tabbar, isTablet, toggleFullscreen } from "../main.js";
import { openEntry, prettyPath, toggleFav } from "../actions.js";
import { placeIcon } from "./browse.js";

const SEG = ["#1F7A6E", "#2F6DB5", "#8A4FB0", "#C27A12", "#A0457A", "#1F6E8A"];

export function homeScreen() {
  const tablet = isTablet();
  const root = h("div", { class: "screen" });
  const search = h("label", { class: "search" }, icon("search", 20),
    h("input", { placeholder: t("Search files and folders"), "aria-label": t("Search"), onkeydown: (e) => e.key === "Enter" && e.target.value.trim() && go(`search/${encodeURIComponent(e.target.value.trim())}`) }));
  const favs = S.prefs.favourites || [];
  const recent = (S.prefs.recent || []).slice(0, tablet ? 6 : 3);
  const kindFor = (p) => {
    const e = p.toLowerCase().split(".").pop();
    if (!p.includes(".")) return "folder";
    return { yaml: "code", yml: "code", json: "code", jpg: "image", jpeg: "image", png: "image", webp: "image", mp4: "video", mp3: "sound", wav: "sound", zip: "zip", rar: "zip", "7z": "zip", pdf: "pdf", dwg: "drawing", dxf: "drawing" }[e] || "file";
  };
  const storage = h("section", { class: "card", style: { padding: "14px", gap: "10px" } }, h("h2", { class: "sub" }, t("Storage")), h("div", { class: "muted", style: { fontSize: "13px" } }, t("Measuring…")));
  const roots = S.me.roots;
  const used = roots.length ? roots[0] : null;
  if (used) {
    const total = used.total, free = used.free;
    storage.replaceChildren(
      h("div", { class: "row-flex" }, h("h2", { class: "sub" }, t("Storage")), h("span", { class: "muted", style: { fontSize: "13px" } }, t("{used} of {total} used", { used: bytes(total - free), total: bytes(total) }))),
      h("div", { style: { display: "flex", height: "10px", borderRadius: "5px", overflow: "hidden", background: "var(--track)", gap: "2px" } },
        h("div", { style: { width: `${total ? ((total - free) / total) * 100 : 0}%`, background: SEG[0] } })),
      h("div", { class: "row-flex wrap muted", style: { gap: "12px", fontSize: "12px" } },
        h("span", null, t("{free} free", { free: bytes(free) })),
        h("a", { href: "#storage/" + used.id, style: { marginInlineStart: "auto", fontWeight: 600, textDecoration: "none" } }, t("Storage map"))));
  }
  const favTile = (f) => h("button", { class: "gtile", style: { border: "1px solid var(--line)", padding: "12px" }, onclick: () => go(`files/${f.path}`), oncontextmenu: (e) => { e.preventDefault(); toggleFav(f.path); } },
    tile(f.path.includes("/") ? kindFor(f.path) : "folder", 40, 20),
    h("div", { style: { display: "flex", flexDirection: "column", gap: "2px" } }, h("span", { class: "n" }, f.label || rootLabel(f.path)), h("span", { class: "m", style: { fontSize: "12px" } }, prettyPath(f.path.split("/").slice(0, -1).join("/")) || rootLabel(f.path))));
  root.append(
    h("div", { class: "pad" },
      h("div", { class: "row-flex" }, h("h1", { class: "title grow" }, t("Files")), tablet ? ibtn(t("Full screen"), "expand", toggleFullscreen) : null),
      search,
      h("div", { class: "chips" }, roots.map((r) => chip(t(r.label), false, () => go(`files/${r.id}`), placeIcon(r.id))))),
    h("div", { class: "scroll", style: { padding: "14px 20px 110px", display: "flex", flexDirection: "column", gap: "14px" } },
      h("div", { style: { display: "flex", flexDirection: "column", gap: "10px" } },
        h("div", { class: "row-flex" }, h("h2", { class: "sub" }, t("Favourites"))),
        favs.length
          ? h("div", { style: { display: "grid", gridTemplateColumns: `repeat(${tablet ? 4 : 2}, minmax(0,1fr))`, gap: "10px" } }, favs.map(favTile))
          : h("div", { class: "muted", style: { fontSize: "14px" } }, t("Use ··· › Add to favourites on any folder to keep it here."))),
      recent.length ? h("div", { style: { display: "flex", flexDirection: "column", gap: "2px" } },
        h("div", { class: "row-flex" }, h("h2", { class: "sub" }, t("Recent")), h("a", { href: "#recent", style: { fontSize: "14px", fontWeight: 600, textDecoration: "none" } }, t("See all"))),
        recent.map((r) => h("div", { class: "frow", style: { paddingInline: "0" }, onclick: () => openRecent(r.path) }, tile(kindFor(r.path)),
          h("div", { class: "grow" }, h("div", { class: "name" }, r.path.split("/").pop()), h("div", { class: "meta" }, `${t(r.what)} ${ago(r.at)}`))))) : null,
      storage),
    tabbar("files"));
  return { el: root };
}

export async function openRecent(path) {
  try {
    const s = await get("stat", { path });
    openEntry({ ...s, path });
  } catch (e) {
    import("../actions.js").then((a) => a.fail(e));
  }
}
