// Every photo from all your folders, like the gallery on a phone: by the month it was taken, or on a map.
import { get, url } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, chip, swap } from "../ui.js";
import { S, nameOf, parentOf } from "../state.js";
import { tabbar, isTablet, backBtn } from "../main.js";
import { openEntry, moreSheet, fail } from "../actions.js";
import { pageMenu } from "../help.js";
import { albumTiles } from "../albums.js";

const PIECE = 240;
// The last answer and where you were, so coming back from a photo is instant.
let seen = null;
const place = { view: "date", shown: PIECE, spot: null };

/** Newest first, by the camera's own clock when the photo has it, otherwise by the file's date. */
export function prepare(items) {
  const two = (n) => String(n).padStart(2, "0");
  return items.map((x) => {
    const d = new Date(x.modified * 1000);
    const day = x.taken || `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}T${two(d.getHours())}:${two(d.getMinutes())}:00`;
    return { ...x, name: nameOf(x.path), kind: "image", dir: false, where: parentOf(x.path), day };
  }).sort((a, b) => (a.day < b.day ? 1 : a.day > b.day ? -1 : a.path < b.path ? -1 : 1));
}

/** Square pictures; a tap opens one (and swiping goes on through this list), a long press shows what else you can do. */
export function photoGrid(list, all = list, extra = null) {
  return h("div", { class: "pgrid", role: "list" }, list.map((x) => {
    let timer = null, held = false;
    const stop = () => { clearTimeout(timer); timer = null; };
    const more = () => moreSheet(x, "", { extra: extra?.(x) });
    return h("button", { class: "pcell", role: "listitem", "aria-label": x.name, title: x.name,
      onpointerdown: (e) => { held = false; if (e.pointerType !== "mouse") timer = setTimeout(() => { held = true; timer = null; more(); }, 520); },
      onpointerup: stop, onpointercancel: stop, onpointerleave: stop,
      oncontextmenu: (e) => { e.preventDefault(); stop(); if (!held && e.pointerType !== "touch") more(); },
      onclick: () => { if (held) { held = false; return; } openEntry(x, { gallery: all }); } },
    pic(x));
  }));
}
function pic(x) {
  const img = h("img", { src: url("thumb", { path: x.path, s: 256, m: x.modified }), alt: "", loading: "lazy", decoding: "async", draggable: "false" });
  img.addEventListener("error", () => img.replaceWith(h("span", { class: "k-image pnone" }, icon("image", 26, 0.3))));
  return img;
}

export function photosScreen() {
  const root = h("div", { class: "screen" });
  const tablet = isTablet();
  let gone = false, timer = null, map = null, watch = null, albums = null;
  let data = seen;

  function byDate() {
    const box = h("div", { class: "scroll", style: { padding: tablet ? "0 28px 120px" : "0 12px 110px" } });
    const list = data.items;
    const lang = document.documentElement.lang;
    const monthOf = (d) => new Date(+d.slice(0, 4), +d.slice(5, 7) - 1, 1).toLocaleDateString(lang, { month: "long", year: "numeric" });
    let at = 0, month = "", grid = null;
    const end = h("div", { style: { height: "1px" } });
    const add = (upTo) => {
      while (at < Math.min(upTo, list.length)) {
        const m = list[at].day.slice(0, 7);
        let j = at;
        while (j < Math.min(upTo, list.length) && list[j].day.slice(0, 7) === m) j++;
        const cells = photoGrid(list.slice(at, j), list);
        if (m === month && grid) grid.append(...cells.childNodes);
        else { month = m; grid = cells; end.before(h("h2", { class: "pmonth" }, monthOf(m)), grid); }
        at = j;
      }
      place.shown = Math.max(place.shown, at);
    };
    box.append(end);
    add(place.shown);
    // More pictures are added as you come near the end, so thousands of photos open as quickly as a few.
    watch = new IntersectionObserver((es) => { if (es.some((e) => e.isIntersecting) && at < list.length) add(at + PIECE); }, { root: box, rootMargin: "800px" });
    watch.observe(end);
    return box;
  }

  function onMap() {
    const box = h("div", { class: "scroll", style: { padding: tablet ? "0 28px 120px" : "0 12px 110px", display: "flex", flexDirection: "column", gap: "14px" } }, h("div", { class: "empty" }, t("Opening the map…")));
    const items = data.items.filter((x) => x.at);
    if (!items.length) {
      box.replaceChildren(h("div", { class: "empty" }, h("div", { class: "big" }, icon("image", 48, 0.3)), data.left ? t("Reading your photos…") : t("None of these photos say where they were taken. Phones save the place only when location is on for the camera.")));
      return box;
    }
    import("./photomap.js").then((m) => m.photoMap(items, data.items.length - items.length, place, photoGrid)).then((v) => { if (gone || place.view !== "map") return v.cleanup(); map?.cleanup(); map = v; box.replaceChildren(v.el); v.ready(); }).catch((e) => box.replaceChildren(h("div", { class: "empty" }, t(e.message))));
    return box;
  }

  function inAlbums() {
    const box = h("div", { class: "scroll", style: { padding: tablet ? "4px 28px 120px" : "4px 20px 110px" } }, albums ? albumTiles(albums) : null);
    get("albums").then((r) => { if (gone || place.view !== "albums") return; if (albums && JSON.stringify(albums) === JSON.stringify(r.albums)) return; albums = r.albums; box.replaceChildren(albumTiles(albums)); }).catch(fail);
    return box;
  }

  function draw() {
    watch?.disconnect(); map?.cleanup(); map = null;
    const n = data?.total ?? 0;
    const count = !data ? t("Looking…") : data.left ? t("Reading dates and places: {n} left", { n: data.left }) : data.truncated ? t("The newest {n}", { n: data.items.length }) : t("{n} photos", { n });
    const set = (v) => () => { if (place.view === v) return; place.view = v; draw(); };
    swap(root,
      h("div", { class: "pad" },
        h("div", { class: "row-flex head" }, backBtn(),
          h("div", { class: "grow ttl" }, h("h1", { class: "title small" }, t("Photos")), h("div", { class: "muted pcount" }, count)), pageMenu("photos")),
        data?.items.length ? h("div", { class: "row-flex", style: { gap: "8px" } }, chip(t("By date"), place.view === "date", set("date"), null, "sm"), chip(t("On a map"), place.view === "map", set("map"), null, "sm"), chip(t("Albums"), place.view === "albums", set("albums"), null, "sm")) : null),
      !data ? h("div", { class: "empty" }, t("Looking through your folders…"))
        : !data.items.length ? h("div", { class: "empty" }, t("None found in the folders you can open."))
        : place.view === "map" ? onMap() : place.view === "albums" ? inAlbums() : byDate(),
      tabbar("files"));
  }

  async function load() {
    try {
      const r = await get("photos");
      if (gone) return;
      const items = prepare(r.items);
      const same = data && data.left === r.left && JSON.stringify(data.items) === JSON.stringify(items);
      const only = data && !same && data.items.length === items.length && r.left && place.view === "date";
      data = seen = { items, total: r.total, truncated: r.truncated, left: r.left };
      // While dates are still being read, only the count changes; the pictures move once, at the end.
      if (only) root.querySelector(".pcount").textContent = t("Reading dates and places: {n} left", { n: r.left });
      else if (!same) draw();
      if (r.left) timer = setTimeout(load, 1500);
    } catch (e) { if (!data) { data = { items: [], total: 0, left: 0 }; draw(); } fail(e); }
  }
  draw();
  load();
  return { el: root, cleanup: () => { gone = true; clearTimeout(timer); watch?.disconnect(); map?.cleanup(); } };
}
