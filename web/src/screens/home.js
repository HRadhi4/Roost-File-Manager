// The Files home: your folders first, then favourites, recent files and storage.
import { get } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, ibtn, btn, tile, bytes, ago } from "../ui.js";
import { S, rootLabel } from "../state.js";
import { go, tabbar, isTablet } from "../main.js";
import { openEntry, prettyPath, toggleFav } from "../actions.js";
import { placeIcon, PLACE_NOTE } from "./browse.js";
import { COLLECTIONS } from "./collection.js";
import { pageMenu, networkFolderGuide } from "../help.js";

const KIND_LABEL = { pictures: "Pictures", videos: "Videos", sounds: "Sounds", documents: "Documents", archives: "Archives", drawings: "Drawings", code: "Code", other: "Other files" };
const KIND_COLOR = { pictures: "var(--k-image)", videos: "var(--k-video)", sounds: "var(--k-sound)", documents: "var(--k-lock)", archives: "var(--k-zip)", drawings: "var(--k-drawing)", code: "var(--k-file)", other: "var(--k-folder)" };

// The last storage numbers, shown straight away (no "Measuring…" flash) while they are checked again.
let lastKinds = null;

export function homeScreen() {
  const tablet = isTablet();
  const root = h("div", { class: "screen" });
  const search = h("label", { class: "search" }, icon("search", 20),
    h("input", { placeholder: t("Search files and folders"), "aria-label": t("Search"), onkeydown: (e) => e.key === "Enter" && e.target.value.trim() && go(`search/${encodeURIComponent(e.target.value.trim())}`) }));
  const favs = S.prefs.favourites || [];
  const recent = (S.prefs.recent || []).slice(0, tablet ? 4 : 3);
  const kindFor = (p) => {
    const e = p.toLowerCase().split(".").pop();
    if (!p.includes(".")) return "folder";
    return { yaml: "code", yml: "code", json: "code", jpg: "image", jpeg: "image", png: "image", webp: "image", mp4: "video", mp3: "sound", wav: "sound", zip: "zip", rar: "zip", "7z": "zip", pdf: "pdf", dwg: "drawing", dxf: "drawing" }[e] || "file";
  };
  const storage = h("section", { class: "card", style: { padding: "14px", gap: "10px" } }, h("h2", { class: "sub" }, t("Storage")), h("div", { class: "muted", style: { fontSize: "13px" } }, t("Measuring…")));
  const roots = S.me.roots;
  if (roots.length) {
    const mapBtn = () => Object.assign(btn(t("Storage map"), () => go(`storage/${roots[0].id}`), "sm", "grid"), { style: "align-self:flex-start" });
    const head = (txt) => h("div", { class: "row-flex" }, h("h2", { class: "sub grow" }, t("Storage")), txt ? h("span", { class: "muted", style: { fontSize: "13px" } }, txt) : null);
    const fill = (d) => {
      const parts = d.kinds.filter((k) => k.size > 0).map((k) => ({ ...k, label: KIND_LABEL[k.kind], color: KIND_COLOR[k.kind] }));
      if (d.system > 0) parts.push({ kind: "system", size: d.system, label: "System and apps", color: "var(--muted)" });
      const pct = (n) => `${d.total ? Math.max(0.6, (n / d.total) * 100) : 0}%`;
      storage.replaceChildren(
        head(t("{used} of {total} used", { used: bytes(d.used), total: bytes(d.total) })),
        h("div", { class: "kbar", role: "img", "aria-label": t("{used} of {total} used", { used: bytes(d.used), total: bytes(d.total) }) },
          parts.map((p) => h("div", { title: `${t(p.label)} · ${bytes(p.size)}`, style: { width: pct(p.size), background: p.color } }))),
        h("div", { class: "klegend" },
          parts.map((p) => h("span", null, h("i", { style: { background: p.color } }), `${t(p.label)} `, h("b", null, bytes(p.size)))),
          h("span", null, h("i", { class: "free" }), `${t("Free")} `, h("b", null, bytes(d.free)))),
        mapBtn());
    };
    if (lastKinds) fill(lastKinds);
    get("storage/kinds").then((d) => {
      if (lastKinds && JSON.stringify(lastKinds) === JSON.stringify(d)) return;
      lastKinds = d;
      fill(d);
    }).catch(() => { if (!lastKinds) storage.replaceChildren(head(), mapBtn()); });
  }
  const favTile = (f) => h("button", { class: "gtile", style: { border: "1px solid var(--line)", padding: "12px" }, onclick: () => go(`files/${f.path}`), oncontextmenu: (e) => { e.preventDefault(); toggleFav(f.path); } },
    tile(f.path.includes("/") ? kindFor(f.path) : "folder", 40, 20),
    h("div", { style: { display: "flex", flexDirection: "column", gap: "2px" } }, h("span", { class: "n" }, f.label || rootLabel(f.path)), h("span", { class: "m", style: { fontSize: "12px" } }, prettyPath(f.path.split("/").slice(0, -1).join("/")) || rootLabel(f.path))));
  // Your folders come first: one big tile per place, with a plain line saying what is in it.
  const placeTile = (r) => h("button", { class: "ptile", onclick: () => go(`files/${r.id}`) },
    h("div", { class: `tile k-place p-${r.id}`, style: { width: "48px", height: "48px" } }, icon(placeIcon(r.id), 26, 0.3)),
    h("div", { class: "txt" }, h("span", { class: "n" }, t(r.label)), PLACE_NOTE[r.id] ? h("span", { class: "m" }, t(PLACE_NOTE[r.id])) : null));
  const recentCard = recent.length ? h("section", { class: "card home-recent" },
    h("div", { class: "row-flex" }, h("h2", { class: "sub" }, t("Recent")), h("a", { href: "#recent", style: { fontSize: "14px", fontWeight: 600, textDecoration: "none" } }, t("See all"))),
    recent.map((r) => h("div", { class: "frow", style: { paddingInline: "0" }, onclick: () => openRecent(r.path) }, tile(kindFor(r.path)),
      h("div", { class: "grow" }, h("div", { class: "name" }, r.path.split("/").pop()), h("div", { class: "meta" }, `${t(r.what)} ${ago(r.at)}`))))) : null;
  root.append(
    h("div", { class: "pad" },
      h("div", { class: "row-flex head" }, h("h1", { class: "title grow" }, t("Files")), pageMenu("home")),
      search),
    h("div", { class: "scroll", style: { padding: tablet ? "4px 28px 120px" : "4px 20px 110px", display: "flex", flexDirection: "column", gap: "22px" } },
      // On a phone the last files come first, as in the Files apps on Android and iPhone.
      tablet ? null : recentCard,
      h("section", { class: "places" }, roots.map(placeTile)),
      // Every photo, video, song… from all your folders, like the collections on a phone.
      h("div", { style: { display: "flex", flexDirection: "column", gap: "10px" } },
        h("h2", { class: "sub" }, t("By type")),
        h("div", { class: "kinds" }, COLLECTIONS.map(([id, label, ic, k]) =>
          h("button", { class: "ktile", onclick: () => go(`collection/${id}`) }, h("div", { class: `tile k-${k}`, style: { width: "40px", height: "40px" } }, icon(ic, 22, 0.3)), h("span", null, t(label)))))),
      favs.length ? h("div", { style: { display: "flex", flexDirection: "column", gap: "10px" } },
        h("div", { class: "row-flex" }, h("h2", { class: "sub" }, t("Favourites"))),
        h("div", { style: { display: "grid", gridTemplateColumns: `repeat(${tablet ? 4 : 2}, minmax(0,1fr))`, gap: "10px" } }, favs.map(favTile))) : null,
      // Storage on the left and recent files on the right (one under the other on a phone).
      tablet ? h("div", { class: "home-pair" + (recent.length ? "" : " one") }, storage, recentCard) : storage,
      favs.length ? null : h("div", { class: "muted", style: { fontSize: "13px" } }, t("Tip: use ··· › Add to favourites on any folder to keep it on this page."))),
    tabbar("files"));
  return { el: root };
}

export async function openRecent(path) {
  try {
    const s = await get("entry", { path });
    openEntry({ ...s, path });
  } catch (e) {
    import("../actions.js").then((a) => a.fail(e));
  }
}
