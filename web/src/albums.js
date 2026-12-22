// Albums: photos from different folders put together under a name. The files stay where they are (just for you).
import { get, post, del } from "./api.js";
import { t } from "./i18n.js";
import { h, icon, btn, sheet, sheetTitle, toast, ask, askText } from "./ui.js";
import { S, changed, nameOf } from "./state.js";
import { go } from "./main.js";
import { fail, isPeek } from "./actions.js";
import { url } from "./api.js";

const PICS = /\.(jpe?g|png|webp|gif|bmp|avif|tiff?|heic|heif|ico)$/i;
/** Can these go into an album? Only pictures that are kept somewhere. */
export const albumable = (paths) => paths.length > 0 && paths.every((p) => PICS.test(p) && !isPeek(p));

export async function newAlbum() {
  const name = await askText(t("New album"), t("Name"), "", t("Make it"));
  if (!name?.trim()) return null;
  try { return (await post("albums", { name: name.trim() })).id; } catch (e) { fail(e); return null; }
}
export async function renameAlbum(a) {
  const name = await askText(t("Rename album"), t("Name"), a.name, t("Save"));
  if (!name?.trim() || name.trim() === a.name) return false;
  try { await post("albums", { id: a.id, name: name.trim() }); return true; } catch (e) { fail(e); return false; }
}
export async function deleteAlbum(a) {
  if (!(await ask(t("Delete the album {name}?", { name: a.name }), t("The photos stay in their folders."), [{ label: t("Delete"), value: true, cls: "danger" }, { label: t("Cancel"), value: false }]))) return false;
  try { await del(`albums/${a.id}`); return true; } catch (e) { fail(e); return false; }
}

const cover = (a, size) => h("span", { class: "acover" + (a.covers.length < 4 ? " one" : ""), style: size ? { width: size, height: size } : null },
  a.covers.length ? a.covers.slice(0, a.covers.length < 4 ? 1 : 4).map((c) => h("img", { src: url("thumb", { path: c.path, s: 256, m: c.modified }), alt: "", loading: "lazy", draggable: "false" })) : icon("image", 26, 0.3));

/** All albums as big tiles, with one to make a new one. */
export const albumTiles = (list) => h("div", { class: "albums" },
  list.map((a) => h("button", { class: "atile", onclick: () => go(`album/${a.id}`) }, cover(a), h("span", { class: "an" }, a.name), h("span", { class: "muted" }, t("{n} photos", { n: a.count })))),
  h("button", { class: "atile new", onclick: async () => { const id = await newAlbum(); if (id) go(`album/${id}`); } }, h("span", { class: "acover one" }, icon("plus", 34, 0)), h("span", { class: "an" }, t("New album"))));

/** Put photos into an album: choose one, or make a new one. */
export async function albumSheet(paths) {
  let list;
  try { list = (await get("albums")).albums; } catch (e) { return fail(e); }
  const put = async (id, name) => {
    try {
      const r = await post(`albums/${id}/items`, { paths, on: true });
      S.selection.clear();
      S.selecting = false;
      changed();
      toast(r.changed ? t("Added to {name}.", { name }) : t("Already in {name}.", { name }), { action: { label: t("Open"), run: () => go(`album/${id}`) } });
    } catch (e) { fail(e); }
  };
  const make = async () => { const id = await newAlbum(); if (id) put(id, (await get("albums")).albums.find((a) => a.id === id)?.name || ""); };
  if (!list.length) return make();
  sheet((close) => [
    sheetTitle(t("Add to album"), paths.length === 1 ? nameOf(paths[0]) : t("{n} photos", { n: paths.length })),
    h("div", { class: "menulist" }, list.map((a) => h("button", { class: "menurow", onclick: () => { close(); put(a.id, a.name); } }, cover(a, "44px"),
      h("span", { class: "grow", style: { minWidth: 0, overflowWrap: "break-word" } }, a.name), h("span", { class: "muted", style: { fontSize: "13px" } }, String(a.count))))),
    btn(t("New album"), () => { close(); make(); }, "big", "plus"),
  ]);
}
