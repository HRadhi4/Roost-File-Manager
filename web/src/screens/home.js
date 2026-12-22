// The Files home: your folders first, then favourites, recent files and storage.
import { get } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, ibtn, btn, tile, bytes, ago } from "../ui.js";
import { S, rootLabel, changed, canCleanUp } from "../state.js";
import { go, tabbar, isTablet } from "../main.js";
import { openEntry, prettyPath, removeFav, openFav, favIsDir } from "../actions.js";
import { placeIcon, PLACE_NOTE } from "./browse.js";
import { COLLECTIONS } from "./collection.js";
import { dot } from "../tags.js";
import { pageMenu, networkFolderGuide } from "../help.js";

const KIND_LABEL = { pictures: "Pictures", videos: "Videos", sounds: "Sounds", documents: "Documents", archives: "Archives", drawings: "Drawings", code: "Code", other: "Other files" };
const KIND_COLOR = { pictures: "var(--k-image)", videos: "var(--k-video)", sounds: "var(--k-sound)", documents: "var(--k-lock)", archives: "var(--k-zip)", drawings: "var(--k-drawing)", code: "var(--k-file)", other: "var(--k-folder)" };

// The last storage numbers, shown straight away (no "Measuring…" flash) while they are checked again.
let lastKinds = null;
// Favourites in "Edit": each tile shows a remove button. Kept here so it lasts while the page redraws.
let favEdit = false, swallowClick = false;

const homeMenu = () => [
  S.me.roots.some((r) => r.level === "edit") ? { label: t("Find and replace in files"), icon: "swap", run: () => go("replace") } : null,
  canCleanUp() ? { label: t("Clean-up helper"), icon: "bin", run: () => go("cleanup") } : null,
];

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
  if (!favs.length) favEdit = false;
  const editFavs = (on) => { favEdit = on; changed(); };
  // A tap opens it (or, in Edit, takes it away). Pressing and holding starts Edit, like a phone's home screen.
  const favTile = (f) => {
    let timer = null, x0 = 0, y0 = 0;
    const stop = () => { clearTimeout(timer); timer = null; };
    return h("button", { class: "gtile fav" + (favEdit ? " editing" : ""), style: { border: "1px solid var(--line)", padding: "12px" },
      "aria-label": favEdit ? `${t("Remove from favourites")}: ${f.label || rootLabel(f.path)}` : null,
      onpointerdown: (e) => { swallowClick = false; if (favEdit || e.button) return; x0 = e.clientX; y0 = e.clientY; timer = setTimeout(() => { timer = null; swallowClick = true; editFavs(true); }, 500); },
      onpointerup: stop, onpointercancel: stop,
      // A finger that moves (scrolling the page) is not a hold.
      onpointermove: (e) => { if (timer && Math.hypot(e.clientX - x0, e.clientY - y0) > 10) stop(); },
      oncontextmenu: (e) => { e.preventDefault(); if (!favEdit) editFavs(true); },
      // The tap that ends a hold lands on the redrawn tile: it must not take that favourite away.
      onclick: () => { if (swallowClick) { swallowClick = false; return; } favEdit ? removeFav(f.path) : openFav(f); } },
    favEdit ? h("span", { class: "fav-x", "aria-hidden": "true" }, icon("close", 14, 0.3)) : null,
    tile(favIsDir(f) ? "folder" : kindFor(f.path), 40, 20),
    h("div", { style: { display: "flex", flexDirection: "column", gap: "2px" } }, h("span", { class: "n" }, f.label || rootLabel(f.path)), h("span", { class: "m", style: { fontSize: "12px" } }, prettyPath(f.path.split("/").slice(0, -1).join("/")) || rootLabel(f.path))));
  };
  // Your folders come first: one big tile per place, with a plain line saying what is in it.
  const placeTile = (r) => h("button", { class: "ptile", onclick: () => go(`files/${r.id}`) },
    h("div", { class: `tile k-place p-${r.id}`, style: { width: "48px", height: "48px" } }, icon(placeIcon(r.id), 26, 0.3)),
    h("div", { class: "txt" }, h("span", { class: "n" }, t(r.label)), PLACE_NOTE[r.id] ? h("span", { class: "m" }, t(PLACE_NOTE[r.id])) : null));
  const recentCard = recent.length ? h("section", { class: "card home-recent" },
    h("div", { class: "row-flex" }, h("h2", { class: "sub" }, t("Recent")), h("a", { href: "#recent", style: { fontSize: "14px", fontWeight: 600, textDecoration: "none" } }, t("See all"))),
    recent.map((r) => h("div", { class: "frow", style: { paddingInline: "0" }, onclick: () => openRecent(r.path) }, tile(kindFor(r.path)),
      h("div", { class: "grow" }, h("div", { class: "name" }, r.path.split("/").pop()), h("div", { class: "meta" }, `${t(r.what)} ${ago(r.at)}`))))) : null;
  // While removing, a tap anywhere else on the page ends it, like a phone's home screen.
  // It is undone in place, without redrawing, so the button that was tapped still does its job.
  if (favEdit) root.addEventListener("pointerdown", (e) => {
    if (!favEdit || e.target.closest(".gtile.fav, .linkbtn, .toast")) return;
    favEdit = false;
    root.querySelectorAll(".gtile.fav.editing").forEach((el) => { el.classList.remove("editing"); el.removeAttribute("aria-label"); });
    root.querySelectorAll(".fav-x, .linkbtn").forEach((el) => el.remove());
  }, true);
  root.append(
    h("div", { class: "pad" },
      h("div", { class: "row-flex head" }, h("h1", { class: "title grow" }, t("Files")), pageMenu("home", homeMenu())),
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
        h("div", { class: "row-flex" }, h("h2", { class: "sub" }, t("Favourites")),
          // No Edit button: press and hold a favourite to start. Done only shows while removing.
          favEdit ? h("button", { class: "linkbtn", onclick: () => editFavs(false) }, t("Done")) : null),
        h("div", { style: { display: "grid", gridTemplateColumns: `repeat(${tablet ? 4 : 2}, minmax(0,1fr))`, gap: "10px" } }, favs.map(favTile))) : null,
      S.tags.tags.length ? h("div", { style: { display: "flex", flexDirection: "column", gap: "10px" } }, h("h2", { class: "sub" }, t("Tags")),
        h("div", { class: "row-flex wrap", style: { gap: "8px" } }, S.tags.tags.map((x) => h("button", { class: "chip", onclick: () => go(`tag/${x.id}`) }, dot(x.color, 12), x.name)))) : null,
      // Storage on the left and recent files on the right (one under the other on a phone).
      tablet ? h("div", { class: "home-pair" + (recent.length ? "" : " one") }, storage, recentCard) : storage,
      favs.length ? null : h("div", { class: "muted", style: { fontSize: "13px" } }, t("Tip: press and hold a folder, then More › Add to favourites, to keep it on this page."))),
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
