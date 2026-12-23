// Browsing a folder: the phone list and the tablet grid (with the side panel), selecting, pasting,
// two panes side by side, drag and drop, and keyboard shortcuts.
import { get, post, url } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, ibtn, chip, btn, tile, bytes, when, whenShort, tickMark, sheet, sheetTitle, toggle, swap, nameText } from "../ui.js";
import { tagDots, tagSheet, loadTags, dot } from "../tags.js";
import { albumSheet, albumable } from "../albums.js";
import { S, changed, canEdit, canUpload, parentOf, nameOf, rootLabel, sortEntries } from "../state.js";
import { go, tabbar, isTablet, savePrefs } from "../main.js";
import {
  openEntry, moreSheet, deletePaths, copyPaths, paste, makeArchive, renameMany, renameOne, shareLink, download,
  newFolder, prettyPath, fail, details, newMenu, hidePaths, lockWithPassword, sendToServer,
  openFav, favIsDir, viewerOf,
} from "../actions.js";
import { uploadSheet, dropTarget } from "../upload.js";
import { pageMenu, tip } from "../help.js";
import { archivePanel } from "./archive.js";
import { remotePane } from "./network.js";

const PLACE_ICONS = { config: "home-config", media: "media", share: "folder-shared", backups: "backup", apps: "folder-apps", ssl: "certificate" };
/** One plain line under each place, saying what is in it. */
export const PLACE_NOTE = { config: "Your setup and YAML files", media: "Pictures, videos and sounds", share: "Files other apps can use", backups: "Home Assistant backups", apps: "Files that other apps keep", ssl: "Security certificates (look only)" };
export const placeIcon = (id) => PLACE_ICONS[id] || "folder";

const meta = (e) => (e.dir ? t("{n} items", { n: e.items ?? 0 }) : e.protected ? t("Protected · unlock to open") : e.kind === "zip" ? `${bytes(e.size)} · ${t("Tap to look inside")}` : `${bytes(e.size)} · ${when(e.modified)}`);

function thumbOr(e, size) {
  if (e.kind === "image" && !e.protected && e.size < 80e6) {
    const img = h("img", { class: size === "big" ? "" : "tile-img", loading: "lazy", alt: "", src: url("thumb", { path: e.path, s: size === "big" ? 384 : 128 }) });
    img.onerror = () => img.replaceWith(size === "big" ? icon("image", 40, 0.3) : tile("image"));
    return img;
  }
  return size === "big" ? icon({ folder: "folder", image: "image", svg: "image", video: "file-video", sound: "file-sound", zip: "file-zip", pdf: "file-pdf", office: "file", code: "file-code", drawing: "file-drawing", lock: "lock" }[e.kind] || "file", 40, 0.3) : tile(e.kind);
}

/** Sort and view choices. */
function viewSheet() {
  // Each choice shows at once in the sheet and in the folder behind it; the sheet stays open.
  sheet((close, redraw) => {
    const tablet = isTablet();
    const key = tablet ? "tablet_view" : "view";
    const cur = S.prefs[key] || (tablet ? "grid" : "list");
    // One redraw per choice: the screen behind changes at once; it only redraws again if saving changed something.
    const set = (patch) => {
      const saved = savePrefs(patch);
      redraw(); changed();
      saved.then(() => { if (Object.keys(patch).some((k) => S.prefs[k] !== patch[k])) { redraw(); changed(); } });
    };
    return [
      sheetTitle(t("Sort and view")),
      h("div", { class: "seg" }, chip(t("List"), cur === "list", () => set({ [key]: "list" }), "menu"), chip(t("Grid"), cur === "grid", () => set({ [key]: "grid" }), "grid")),
      h("div", { style: { fontSize: "14px", fontWeight: 600 } }, t("Sort by")),
      h("div", { class: "row-flex", style: { gap: "8px" } }, [["name", t("Name")], ["date", t("Newest")], ["size", t("Biggest")]].map(([v, l]) => chip(l, (S.prefs.sort || "name") === v, () => set({ sort: v }), null, "grow"))),
      // Always there, so the window keeps its height; a list has no sizes, so then it is greyed out.
      h("div", { class: cur === "grid" ? "vsize" : "vsize off", inert: cur !== "grid" }, h("div", { style: { fontSize: "14px", fontWeight: 600 } }, t("Size")),
        h("div", { class: "seg" }, [["small", t("Small")], ["medium", t("Medium")], ["large", t("Large")]].map(([v, l]) => chip(l, (S.prefs.grid_size || "medium") === v, () => set({ grid_size: v }))))),
      h("div", { class: "setrow" }, h("div", { class: "grow t" }, t("Show hidden files")), toggle(!!S.prefs.show_hidden, t("Show hidden files"), (v) => set({ show_hidden: v }))),
      tablet ? h("div", { class: "setrow" }, icon("two-panes", 20), h("div", { class: "grow", style: { display: "flex", flexDirection: "column", gap: "2px" } }, h("span", { class: "t" }, t("Side by side")), h("span", { class: "muted", style: { fontSize: "13px" } }, t("Two folders next to each other, to drag files across"))),
        toggle(!!S.prefs.two_panes, t("Side by side"), (v) => set({ two_panes: v }))) : null,
    ];
  });
}

// ---------- one file list, used by the main view and each pane ----------
// Phones and tablets: no drag and drop (a long press chooses instead).
const COARSE = matchMedia("(pointer: coarse)").matches;
// Tablets and computers: places and favourites in a list on the left, whatever the width. Beside it is this much room.
const SIDE = () => (window.innerWidth < 1000 ? 212 : 232);
const mainWidth = () => window.innerWidth - (isTablet() ? SIDE() : 0);
// When a tap last chose something (the list is redrawn, so this lives outside it).
let tapped = 0, held = 0, holding = false;
// Letting go after a long press also counts as a click, however long the press was: that click does nothing more.
["pointerup", "pointercancel"].forEach((ev) => document.addEventListener(ev, () => { if (holding) { holding = false; held = Date.now(); } }, true));

function fileList(entries, opts) {
  const { onOpen, onSelect, selected, grid, dir, dragGroup } = opts;
  const wrap = h("div", { class: grid ? `grid gs-${S.prefs.grid_size || "medium"}` : "rows", role: "list" });
  for (const e of entries) {
    const isSel = selected.has(e.path);
    const start = (ev) => {
      if (!dragGroup) return;
      const paths = selected.has(e.path) ? [...selected] : [e.path];
      release();
      ev.dataTransfer.setData("application/x-roost", JSON.stringify({ paths, from: dragGroup }));
      ev.dataTransfer.effectAllowed = "copyMove";
      const ghost = h("div", { class: "drag-ghost" }, h("div", { class: "tile k-folder", style: { width: "36px", height: "36px", borderRadius: "10px" } }, icon("copy", 20)), t("{n} items", { n: paths.length }), icon("arrow-right", 18, 0));
      document.body.append(ghost);
      ghost.style.top = "-200px";
      ev.dataTransfer.setDragImage(ghost, 20, 20);
      setTimeout(() => ghost.remove(), 0);
    };
    let pressTimer;
    // A long press, with a finger or the mouse, starts choosing. The phone then also sends its own "right click"
    // and a tap when the finger lifts; both are ignored, so only the choosing bar shows.
    const press = (ev) => {
      if (ev.button || ev.ctrlKey || ev.shiftKey || ev.metaKey) return;
      release();
      downAt = [ev.clientX, ev.clientY];
      pressTimer = setTimeout(() => { pressTimer = null; held = Date.now(); holding = true; onSelect(e, true); }, 520);
    };
    const release = () => { clearTimeout(pressTimer); pressTimer = null; };
    // Touch screens: while choosing, a short tap chooses on finger lift (some phone browsers drop the click on
    // items that can be dragged). The click that follows is then skipped.
    let downAt = null;
    const lift = (ev) => {
      const wasTimer = pressTimer; release();
      if (ev.pointerType === "mouse" || !downAt || !wasTimer) return;
      const moved = Math.abs(ev.clientX - downAt[0]) > 10 || Math.abs(ev.clientY - downAt[1]) > 10;
      downAt = null;
      if (!moved && S.selecting && !justHeld()) { tapped = Date.now(); onSelect(e, false, ev); }
    };
    const justHeld = () => holding || Date.now() - held < 350;
    const click = (ev) => {
      if (justHeld() || Date.now() - tapped < 700) return;
      if (S.selecting || ev.ctrlKey || ev.metaKey || ev.shiftKey) return onSelect(e, false, ev);
      onOpen(e, ev);
    };
    const common = {
      role: "listitem", tabindex: "0", draggable: dragGroup && !COARSE ? "true" : null, ondragstart: start,
      onpointerdown: press, onpointerup: lift, onpointerleave: release, onpointercancel: release, onclick: click,
      ondblclick: () => onOpen(e),
      onkeydown: (ev) => { if (ev.key === "Enter") onOpen(e); if (ev.key === " ") { ev.preventDefault(); onSelect(e, false, ev); } },
      oncontextmenu: (ev) => { ev.preventDefault(); if (ev.pointerType === "touch" || justHeld() || pressTimer) return; moreSheet(e, dir); },
      onpointermove: (ev) => { if (pressTimer && (Math.abs(ev.movementX) > 6 || Math.abs(ev.movementY) > 6)) release(); },
      "aria-selected": isSel ? "true" : "false",
    };
    if (e.dir && dragGroup) {
      // Dropping onto a folder puts things inside it.
      common.ondragover = (ev) => { if (ev.dataTransfer.types.includes("application/x-roost")) { ev.preventDefault(); ev.currentTarget.classList.add("drop"); } };
      common.ondragleave = (ev) => ev.currentTarget.classList.remove("drop");
      common.ondrop = (ev) => { ev.preventDefault(); ev.stopPropagation(); ev.currentTarget.classList.remove("drop"); handleDrop(ev, e.path); };
    }
    // No ⋯ on each file: press and hold (or right-click) selects it, and More in the bar below holds the rest.
    const right = S.selecting || isSel ? tickMark(isSel) : null;
    if (grid) {
      wrap.append(h("div", { class: `gtile ${isSel ? "sel" : ""}`, ...common },
        S.selecting || isSel ? h("span", { class: "gcheck" + (isSel ? " on" : ""), "aria-hidden": "true" }, isSel ? icon("check", 18, 0) : null) : null,
        h("div", { class: `pic k-${e.kind}` }, thumbOr(e, "big")),
        h("div", { class: "txt" }, h("span", { class: "n cut", title: e.name, "data-name": e.name }, e.name), h("span", { class: "m" }, tagDots(e.path), e.dir ? t("{n} items", { n: e.items ?? 0 }) : e.protected ? t("Protected") : S.prefs.grid_size === "small" ? bytes(e.size) : `${bytes(e.size)} · ${whenShort(e.modified)}`))));
    } else {
      wrap.append(h("div", { class: `frow ${isSel ? "sel" : ""}`, ...common },
        thumbOr(e), h("div", { class: "grow", style: { display: "flex", flexDirection: "column", gap: "2px" } }, h("div", { class: "name", title: e.name }, nameText(e.name)), h("div", { class: "meta" }, tagDots(e.path), meta(e))), right));
    }
  }
  if (!entries.length) {
    wrap.append(h("div", { class: "empty" }, h("div", { class: "big" }, icon("folder", 48, 0.3)), t("This folder is empty."),
      dir && canUpload(dir) ? h("div", { class: "row-flex", style: { gap: "10px", justifyContent: "center", flexWrap: "wrap", marginTop: "6px" } },
        btn(t("Upload here"), () => uploadSheet(dir), "primary", "upload"),
        btn(t("New folder"), () => newFolder(dir), "", "folder-add")) : null));
  }
  return wrap;
}

/** Things dropped from one pane (or a folder row) onto a folder. */
export function handleDrop(ev, destPath) {
  let data;
  try { data = JSON.parse(ev.dataTransfer.getData("application/x-roost")); } catch { return; }
  if (!data?.paths?.length) return;
  const op = ev.shiftKey ? "move" : "copy";
  if (data.from?.startsWith("net:")) {
    const id = data.from.slice(4);
    post(`net/${id}/get`, { paths: data.paths, dest: destPath }).then((r) => import("../jobs.js").then((j) => j.track(r.job, { onDone: changed }))).catch(fail);
    return;
  }
  if (data.paths.every((p) => parentOf(p) === destPath)) return;
  paste(destPath, { op, paths: data.paths });
}

// ---------- the screen ----------
// The last listing of each folder, so going back to it or redrawing it shows it at once.
const seen = new Map();
const seenKey = (path) => `${path}|${S.prefs.show_hidden ? 1 : 0}`;

export function browseScreen(path) {
  const tablet = isTablet();
  const st = { entries: [], dir: path, level: "none", free: 0, total: 0, loading: true, error: null, focus: null };
  const before = seen.get(seenKey(path));
  if (before) Object.assign(st, before, { loading: false });
  const root = h("div", { class: "screen" });
  const ctrl = new AbortController();

  const select = (e, fromPress, ev) => {
    if (ev?.shiftKey && st.lastClicked) {
      const list = sortEntries(st.entries);
      const a = list.findIndex((x) => x.path === st.lastClicked);
      const b = list.findIndex((x) => x.path === e.path);
      for (const x of list.slice(Math.min(a, b), Math.max(a, b) + 1)) S.selection.add(x.path);
    } else if (S.selection.has(e.path)) S.selection.delete(e.path);
    else S.selection.add(e.path);
    st.lastClicked = e.path;
    S.selecting = S.selection.size > 0;
    if (fromPress && navigator.vibrate) navigator.vibrate(15);
    draw();
  };

  // One tap opens, on tablets the same as on phones. Choosing one item shows it in the side panel.
  const open = (e) => openEntry(e);

  async function load() {
    try {
      const [r] = await Promise.all([get("list", { path, hidden: S.prefs.show_hidden ? "true" : "false" }), S.tags.tags.length ? loadTags().then((c) => { if (c) queueMicrotask(draw); }) : null]);
      const fresh = { entries: r.entries, level: r.level, free: r.free, total: r.total, name: r.name };
      const same = before && !st.error && JSON.stringify(before) === JSON.stringify(fresh);
      seen.set(seenKey(path), fresh);
      if (seen.size > 40) seen.delete(seen.keys().next().value);
      // Nothing changed since the copy already on screen: don't draw it again.
      if (same) return;
      Object.assign(st, fresh, { loading: false, error: null });
      if (st.focus) st.focus = r.entries.find((e) => e.path === st.focus.path) || null;
    } catch (e) {
      st.loading = false;
      st.error = e;
    }
    draw();
  }

  /** "16 folders, 924 files" for what is in this folder. */
  function counts() {
    const shown = st.entries.filter((e) => S.prefs.show_hidden || !e.name.startsWith("."));
    const dirs = shown.filter((e) => e.dir).length;
    const files = shown.length - dirs;
    return t("{folders}, {files}", { folders: dirs === 1 ? t("1 folder") : t("{n} folders", { n: dirs }), files: files === 1 ? t("1 file") : t("{n} files", { n: files }) });
  }

  function header() {
    const chev = "chevron-right";
    const parts = path.split("/");
    const crumbs = h("nav", { class: "crumbs", "aria-label": t("Where you are") },
      parts.map((p, i) => {
        const label = i === 0 ? rootLabel(p) : p;
        const to = parts.slice(0, i + 1).join("/");
        return i < parts.length - 1 ? [h("a", { onclick: () => go(`files/${to}`), href: `#files/${encodeURI(to)}` }, label), icon(chev, 14, 0)] : h("b", null, label);
      }));
    const searchBox = h("label", { class: "search", style: tablet ? { width: "300px", minWidth: "120px" } : null }, icon("search", 20),
      h("input", { placeholder: t("Search files and folders"), "aria-label": t("Search"),
        onkeydown: (e) => e.key === "Enter" && e.target.value.trim() && go(`search/${encodeURIComponent(e.target.value.trim())}?${encodeURIComponent(path)}`) }));
    const places = h("div", { class: "chips" }, S.me.roots.map((r) => chip(t(r.label), parts[0] === r.id, () => go(`files/${r.id}`), placeIcon(r.id))));
    const used = st.total ? Math.round(((st.total - st.free) / st.total) * 100) : 0;
    // The ⋮ menu: the same place on every page. Selecting and showing hidden files live there, as in other file managers.
    const stopSel = () => { S.selection.clear(); S.selecting = false; draw(); };
    const selAll = () => { st.entries.forEach((e) => S.selection.add(e.path)); S.selecting = true; draw(); };
    const menu = pageMenu("folder", S.selecting ? [
      { label: t("Select all"), icon: "select-box", run: selAll },
      { label: t("Swap"), icon: "swap", run: () => { const was = new Set(S.selection); S.selection.clear(); st.entries.forEach((e) => !was.has(e.path) && S.selection.add(e.path)); draw(); } },
      S.selection.size >= 2 ? { label: t("Between"), icon: "selection", run: () => { const list = sortEntries(st.entries); const idx = list.map((e, i) => (S.selection.has(e.path) ? i : -1)).filter((i) => i >= 0); list.slice(Math.min(...idx), Math.max(...idx) + 1).forEach((e) => S.selection.add(e.path)); draw(); } } : null,
    ] : [
      { label: t("Select files"), icon: "select-box", run: () => { S.selecting = true; draw(); } },
      path && canEdit(path) ? { label: t("Find and replace in files"), icon: "swap", run: () => go(`replace/${path}`) } : null,
      tablet ? null : { label: t("Sort and view"), icon: "sort", run: viewSheet },
      !tablet && canUpload(path) ? { label: t("New folder"), icon: "folder-add", run: () => newFolder(path) } : null,
      !tablet && canUpload(path) ? { label: t("Upload"), icon: "upload", run: () => uploadSheet(path) } : null,
      { label: t("Show hidden files"), icon: "eye", on: !!S.prefs.show_hidden, run: () => savePrefs({ show_hidden: !S.prefs.show_hidden }).then(() => { changed(); load(); }) },
    ]);
    // While selecting, the top line says how many are selected, with ✕ to stop (as on Android phones).
    const selHead = () => h("div", { class: "row-flex head" },
      ibtn(t("Stop selecting"), "close", stopSel, { class: "bare" }),
      h("h1", { class: "title small grow" }, t("{n} selected", { n: S.selection.size })),
      tablet ? btn(S.selection.size === st.entries.length && st.entries.length ? t("Select none") : t("Select all"), () => (S.selection.size === st.entries.length ? (S.selection.clear(), draw()) : selAll())) :
        ibtn(S.selection.size === st.entries.length && st.entries.length ? t("Select none") : t("Select all"), "select-box", () => (S.selection.size === st.entries.length ? (S.selection.clear(), draw()) : selAll())),
      menu);
    if (tablet) {
      // Where you are sits next to the title when there is room, or on its own line under it.
      const roomy = mainWidth() >= 960;
      return h("div", { class: "pad" },
        S.selecting ? selHead() : h("div", { class: "row-flex head" },
          h("h1", { class: "title" }, t("Files")), roomy ? h("div", { style: { marginInlineStart: "8px", minWidth: 0, flexShrink: 1 } }, crumbs) : null, h("div", { class: "grow" }),
          searchBox,
          // Words next to the icons, so nobody has to guess what a button does.
          // A narrow tablet has room for the icons only.
          mainWidth() < 960 ? ibtn(t("View"), "sort", viewSheet) : btn(t("View"), viewSheet, "", "sort"),
          !(canUpload(path) || S.me.user.admin) ? null : mainWidth() < 960 ? ibtn(t("New"), "plus", () => newMenu(path)) : btn(t("New"), () => newMenu(path), "", "plus"),
          !canUpload(path) ? null : mainWidth() < 640 ? ibtn(t("Upload"), "upload", () => uploadSheet(path), { class: "primary" }) : btn(t("Upload"), () => uploadSheet(path), "primary", "upload"), menu),
        h("div", { class: "row-flex", style: { gap: "8px" } }, !roomy || S.selecting ? h("div", { class: "grow", style: { minWidth: 0 } }, crumbs) : h("div", { class: "grow" }), h("div", { class: "muted", style: { fontSize: "14px", whiteSpace: "nowrap" } }, `${counts()} · ${t("{free} free of {total}", { free: bytes(st.free), total: bytes(st.total) })}`)));
    }
    return h("div", { class: "pad" },
      S.selecting ? selHead() : h("div", { class: "row-flex head" }, h("h1", { class: "title grow" }, t("Files")), menu),
      searchBox, places,
      h("div", { style: { display: "flex", flexDirection: "column", gap: "8px" } },
        h("div", { class: "row-flex", style: { gap: "6px" } }, h("div", { class: "grow" }, crumbs), h("span", { class: "muted", style: { fontSize: "14px", whiteSpace: "nowrap" } }, t("{free} free", { free: bytes(st.free) }))),
        st.loading ? null : h("div", { class: "muted", style: { fontSize: "13px" } }, counts()),
        h("div", { class: "bar" }, h("div", { style: { width: used + "%" } }))));
  }

  const share = (paths) => shareLink(paths.length === 1 ? paths[0] : { paths, title: nameOf(path) });

  // The same things have longer names in More. What is in the bar, or on the panel beside the files, is never in More too.
  const IN_MORE = () => ({ [t("ZIP")]: [t("Make an archive")], [t("Download")]: [t("Download"), t("Download as ZIP")], [t("Share")]: [t("Share link")], [t("Lock")]: [t("Lock with a password")],
    [t("Send")]: [t("Send to a server")], [t("Album")]: [t("Add to album")], [t("Hide")]: [t("Hide"), t("Show it again")] });
  const notTwice = (acts, one) => {
    const names = IN_MORE();
    return [...acts.flatMap((a) => names[a[0]] || [a[0]]), ...(tablet && panelFor() === one ? [t("Open")] : [])];
  };

  function selectionBar() {
    if (!S.selecting) return null;
    const paths = [...S.selection];
    const n = paths.length;
    // Everything you can do with what is selected, in the order most file managers use:
    // Move, Copy, Rename, Delete first, then the rest. [label, icon, do it, can do it now, main on phones]
    const acts = [
      [t("Move"), "move", () => copyPaths(paths, "move"), n > 0 && canEdit(path), true],
      [t("Copy"), "copy", () => copyPaths(paths, "copy"), n > 0, true],
      [t("Rename"), "pencil", () => (n === 1 ? renameOne(paths[0]) : renameMany(paths)), n > 0 && canEdit(path), true],
      [t("Delete"), "bin", () => deletePaths(paths), n > 0 && canEdit(path), true],
      // A share link only where links are switched on, so the button never just says "no".
      [t("Share"), "share", () => share(paths), (n === 1 || (n > 1 && paths.every((p) => st.entries.some((x) => x.path === p && !x.dir)))) && !!path && canEdit(path) && !!S.me.share_links, false],
      [t("ZIP"), "file-zip", () => makeArchive(paths, path), n > 0 && canUpload(path), false],
      [t("Download"), "download", () => paths.forEach((p) => download(p)), n > 0, false],
      [t("Hide"), "eye-off", () => hidePaths(paths, true), n > 0 && canEdit(path), false],
      [t("Lock"), "lock", () => lockWithPassword(paths, path), n > 0 && canUpload(path), false],
      [t("Send"), "network-drive", () => sendToServer(paths), n > 0 && S.me.user.admin, false],
      [t("Album"), "image-add", () => albumSheet(paths), albumable(paths), false],
      [t("Tags"), "palette", () => tagSheet(paths), n > 0, false],
      [t("Details"), "info", () => details(paths[0]), n === 1, false],
    ];
    // The four main buttons always stay in their places (greyed out when they can't be used), so hands learn them.
    const b = ([label, ic, fn, ok]) => h("button", { onclick: fn, disabled: !ok, "aria-label": label, class: ic === "more" ? "dots" : null }, icon(ic, 22), label);
    const main = acts.filter((a) => a[4]);
    const rest = acts.filter((a) => !a[4] && a[3]);
    const more_ = (list) => sheet((close) => [
      sheetTitle(t("{n} selected", { n })),
      h("div", { class: "actgrid" }, list.map(([label, ic, fn]) => h("button", { onclick: () => { close(); fn(); } }, icon(ic, 24), h("span", null, label)))),
    ]);
    const one = n === 1 ? st.entries.find((x) => x.path === paths[0]) : null;
    const more = one ? b([t("More"), "more", () => moreSheet(one, path, { skip: notTwice(main, one) }), true]) : b([t("More"), "more", () => more_(rest), rest.length > 0]);
    if (tablet) {
      // The everyday things are on the bar. What is rarely needed is in More, the same at every width.
      const daily = [t("Share"), t("Download")];
      const shown = rest.filter((a) => daily.includes(a[0])), left = rest.filter((a) => !shown.includes(a));
      return h("div", { class: "selbar", role: "toolbar", "aria-label": t("Selected items") },
        h("span", { class: "count" }, t("{n} selected", { n })), main.map(b), shown.map(b),
        b([t("More"), "more", () => (one ? moreSheet(one, path, { skip: notTwice([...main, ...shown], one) }) : more_(left)), one || left.length > 0]),
        b([t("Done"), "close", () => { S.selection.clear(); S.selecting = false; draw(); }, true]));
    }
    return h("div", { class: "selbar fit", role: "toolbar", "aria-label": t("Selected items") }, main.map(b), more);
  }

  function pasteBar() {
    if (!S.clipboard || S.selecting) return null;
    const c = S.clipboard, mv = c.op !== "copy";
    return h("div", { class: "selbar", role: "toolbar" },
      h("span", { class: "count grow" }, mv ? t("{n} ready to move", { n: c.paths.length }) : t("{n} ready to copy", { n: c.paths.length })),
      canUpload(path) ? h("button", { class: "selmain", onclick: () => paste(path) }, icon(mv ? "move" : "copy", 22), mv ? t("Move here") : t("Copy here")) : null,
      h("button", { onclick: () => { S.clipboard = null; draw(); } }, icon("close", 22), t("Cancel")));
  }

  /** The one file shown on the panel beside the files, if any. */
  function panelFor() {
    const one = S.selection.size === 1 ? st.entries.find((x) => S.selection.has(x.path)) : null;
    // On a small tablet the files keep the room; Open is in More there.
    return st.focus || (S.prefs.two_panes || mainWidth() < 760 ? null : one);
  }
  function sidePanel() {
    const e = panelFor();
    if (!e) return null;
    if (e.kind === "zip") return archivePanel(e, path, { compact: true, onClose: () => { st.focus = null; draw(); } });
    return h("aside", { class: "aside", "aria-label": e.name },
      h("div", { class: "row-flex", style: { gap: "12px" } }, tile(e.kind, 48, 24), h("div", { class: "grow" }, h("h2", null, e.name), h("div", { class: "muted", style: { fontSize: "13px" } }, meta(e))),
        ibtn(t("Close"), "close", () => { st.focus = null; S.selection.clear(); S.selecting = false; draw(); }, { class: "bare" })),
      e.kind === "image" && !e.protected ? h("img", { src: url("thumb", { path: e.path, s: 768 }), alt: "", style: { width: "100%", borderRadius: "14px", background: "var(--soft)" } }) : null,
      btn(e.editable && !viewerOf(e) ? t("Edit") : t("Open"), () => openEntry(e), "dark", e.editable && !viewerOf(e) ? "file-code" : "eye"),
    );
  }

  function draw() {
    const grid = tablet ? (S.prefs.tablet_view || "grid") === "grid" : S.prefs.view === "grid";
    let body;
    if (st.loading) body = h("div", { class: "empty" }, t("Opening…"));
    else if (st.error) body = h("div", { class: "empty" }, h("div", { class: "big" }, icon("warning", 48, 0.3)), t(st.error.message), btn(t("Back to places"), () => go("files"), "primary"));
    else if (tablet && S.prefs.two_panes) {
      body = h("div", { class: "row-flex", style: { gap: "16px", alignItems: "stretch", flexGrow: 1, minHeight: 0, padding: "0 28px 172px" } },
        pane(path, sortEntries(st.entries), grid), remotePane(S.rightPane || S.me.roots[1]?.id || S.me.roots[0]?.id, { handleDrop, fileList, sortEntries }));
    } else {
      const list = fileList(sortEntries(st.entries), { onOpen: open, onSelect: select, selected: S.selection, grid, dir: path, dragGroup: "local" });
      // Shown once, until "Got it": the actions that are otherwise hidden behind a press.
      const touch = matchMedia("(pointer: coarse)").matches;
      const holdTip = st.entries.length ? tip("hold", touch
        ? t("Press and hold a file to select it. More shows everything else you can do with it.")
        : t("Press and hold a file to select it. Right-click it to see everything you can do with it.")) : null;
      body = tablet
        ? h("div", { class: "row-flex", style: { gap: "20px", alignItems: "flex-start", flexGrow: 1, minHeight: 0, padding: "0 28px" } },
            h("div", { class: "grow scroll", style: { alignSelf: "stretch" } }, holdTip, list), sidePanel())
        : h("div", { class: "scroll" }, holdTip, list);
    }
    // Computers and tablets: places and favourites in a list on the left, like Windows Explorer or Mac Finder.
    // Phones have the place buttons above the files.
    const side = tablet ? sideList() : null;
    swap(root,
      ...(side ? [h("div", { class: "wide-wrap" }, side, h("div", { class: "wide-main" }, header(), body))] : [header(), body]),
      !tablet && (canUpload(path) || S.me.user.admin) && !S.selecting && !S.clipboard ? h("button", { class: "fab", onclick: () => newMenu(path, { withUpload: true }) }, icon("plus", 22, 0.25), t("New")) : null,
      selectionBar(), pasteBar(), tabbar("files"));
    if (tablet) root.querySelector(".scroll")?.style.setProperty("padding-bottom", "120px");
  }

  function sideList() {
    const here = path.split("/")[0];
    const row = (label, ic, to, on, k = "") => h("a", { class: "side-row" + (on ? " on" : ""), href: `#files/${encodeURI(to)}`, onclick: (ev) => { ev.preventDefault(); go(`files/${to}`); } },
      h("span", { class: `tile ${k || "k-place p-" + to.split("/")[0]}`, style: { width: "32px", height: "32px" } }, icon(ic, 18, 0.3)), h("span", { class: "side-txt" }, label));
    const favs = S.prefs.favourites || [];
    return h("nav", { class: "side-list", style: { width: SIDE() + "px" }, "aria-label": t("Places") },
      h("div", { class: "side-head" }, t("Places")),
      S.me.roots.map((r) => row(t(r.label), placeIcon(r.id), r.id, here === r.id && !favs.some((f) => f.path === path))),
      favs.length ? [h("div", { class: "side-head" }, t("Favourites")), favs.map((f) => favIsDir(f) ? row(f.label || nameOf(f.path) || rootLabel(f.path), "folder", f.path, f.path === path, "k-folder")
        : h("a", { class: "side-row", href: "#", onclick: (ev) => { ev.preventDefault(); openFav(f); } },
          h("span", { class: "tile k-file", style: { width: "32px", height: "32px" } }, icon("file", 18, 0.3)), h("span", { class: "side-txt" }, f.label || nameOf(f.path))))] : null,
      S.tags.tags.length ? [h("div", { class: "side-head" }, t("Tags")), S.tags.tags.map((x) => h("a", { class: "side-row", href: `#tag/${x.id}` },
        h("span", { class: "tile", style: { width: "32px", height: "32px", background: "none" } }, dot(x.color, 14)), h("span", { class: "side-txt" }, x.name)))] : null);
  }

  function pane(p, entries, grid) {
    const panel = h("section", { class: "pane", "aria-label": prettyPath(p) },
      h("div", { class: "pane-head" }, tile("folder", 44), h("div", { class: "grow" }, h("div", { style: { fontSize: "16px", fontWeight: 600 } }, rootLabel(p.split("/")[0])),
        h("div", { class: "muted", style: { fontSize: "13px" } }, prettyPath(p) + (S.selection.size ? " · " + t("{n} selected", { n: S.selection.size }) : ""))),
        parentOf(p) ? ibtn(t("Up one level"), "arrow-up", () => go(`files/${parentOf(p)}`)) : null),
      h("div", { class: "rows" }, fileList(entries, { onOpen: (e) => openEntry(e), onSelect: select, selected: S.selection, grid: false, dir: p, dragGroup: "local" })));
    panel.addEventListener("dragover", (ev) => ev.dataTransfer.types.includes("application/x-roost") && ev.preventDefault());
    panel.addEventListener("drop", (ev) => { ev.preventDefault(); handleDrop(ev, p); });
    return panel;
  }

  // Keyboard: Ctrl+C / X / V, Ctrl+A, Delete, F2.
  const onKey = (e) => {
    if (e.target.closest("input,textarea,select,.cm-editor") || document.querySelector(".sheet-wrap")) return;
    const mod = e.ctrlKey || e.metaKey;
    const paths = [...S.selection];
    if (mod && e.key === "a") { e.preventDefault(); st.entries.forEach((x) => S.selection.add(x.path)); S.selecting = true; draw(); }
    else if (mod && e.key === "c" && paths.length) copyPaths(paths, "copy");
    else if (mod && e.key === "x" && paths.length && canEdit(path)) copyPaths(paths, "move");
    else if (mod && e.key === "v" && S.clipboard && canUpload(path)) paste(path);
    else if (e.key === "Delete" && paths.length && canEdit(path)) deletePaths(paths);
    else if (e.key === "F2" && paths.length === 1 && canEdit(path)) renameOne(paths[0]);
    else if (e.key === "Escape" && S.selecting) { S.selection.clear(); S.selecting = false; draw(); }
    else if ((e.key === "Backspace" || (e.altKey && e.key === "ArrowUp")) && parentOf(path)) go(`files/${parentOf(path)}`);
    else if (e.key === "Enter" && paths.length === 1) { const one = st.entries.find((x) => x.path === paths[0]); if (one) open(one); }
  };
  document.addEventListener("keydown", onKey);
  dropTarget(root, () => path);
  draw();
  load();
  return { el: root, cleanup: () => { ctrl.abort(); document.removeEventListener("keydown", onKey); } };
}

export { fileList, sortEntries };
