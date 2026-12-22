// One album: its photos, a slideshow, sharing it, and choosing which photos are in it.
import { get, post, url } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, btn, ibtn, sheet, sheetTitle, swap, toast } from "../ui.js";
import { S, nameOf, canEdit } from "../state.js";
import { go, tabbar, isTablet, backBtn, goBack } from "../main.js";
import { openEntry, fail, shareLink } from "../actions.js";
import { pageMenu } from "../help.js";
import { photoGrid, prepare } from "./photos.js";
import { renameAlbum, deleteAlbum } from "../albums.js";

export function albumScreen(id) {
  const root = h("div", { class: "screen" });
  const tablet = isTablet();
  let a = null, gone = false;

  const remove = async (x) => {
    try {
      await post(`albums/${id}/items`, { paths: [x.path], on: false });
      load();
      toast(t("Taken out of the album."), { action: { label: t("Undo"), run: () => post(`albums/${id}/items`, { paths: [x.path], on: true }).then(load).catch(fail) } });
    } catch (e) { fail(e); }
  };
  const canShare = () => S.me.share_links && a.items.length && a.items.every((x) => canEdit(x.path));
  const show = () => { S.autoShow = true; openEntry(a.items[0], { gallery: a.items }); };

  function draw() {
    const has = a?.items.length;
    swap(root,
      h("div", { class: "pad" }, h("div", { class: "row-flex head" }, backBtn(),
        h("div", { class: "grow ttl" }, h("h1", { class: "title small" }, a ? a.name : t("Album")), h("div", { class: "muted" }, a ? t("{n} photos", { n: a.items.length }) : t("Looking…"))),
        has && tablet ? btn(t("Slideshow"), show, "", "play") : null,
        has ? (tablet ? btn(t("Add photos"), pick, "primary", "plus") : ibtn(t("Add photos"), "plus", pick)) : null,
        a ? pageMenu("album", [
          has && !tablet ? { label: t("Slideshow"), icon: "play", run: show } : null,
          canShare() ? { label: t("Share this album"), icon: "share", run: () => shareLink({ paths: a.items.map((x) => x.path), title: a.name }) } : null,
          { label: t("Rename"), icon: "pencil", run: async () => { if (await renameAlbum(a)) load(); } },
          { label: t("Delete this album"), icon: "bin", run: async () => { if (await deleteAlbum(a)) goBack(); } },
        ]) : null)),
      !a ? h("div", { class: "empty" }, t("Looking…"))
        : !has ? h("div", { class: "empty" }, h("div", { class: "big" }, icon("image", 48, 0.3)), btn(t("Add photos"), pick, "primary", "plus"))
        : h("div", { class: "scroll", style: { padding: tablet ? "0 28px 120px" : "0 12px 110px" } },
          photoGrid(a.items, a.items, (x) => [[t("Take out of the album"), "minus", () => remove(x)]])),
      tabbar("files"));
  }

  /** All your photos with a tick on those in the album. */
  async function pick() {
    let all;
    try { all = prepare((await get("photos")).items); } catch (e) { return fail(e); }
    if (gone) return;
    const was = new Set(a.items.map((x) => x.path)), now = new Set(was);
    if (!all.length) return toast(t("None found in the folders you can open."));
    sheet((close) => {
      const grid = h("div", { class: "pgrid pick" });
      const box = h("div", { class: "pickbox" }, grid);
      let at = 0;
      const more = () => {
        all.slice(at, at + 150).forEach((x) => {
          const b = h("button", { class: "pcell" + (now.has(x.path) ? " on" : ""), role: "checkbox", "aria-checked": String(now.has(x.path)), "aria-label": x.name, title: x.name, onclick: () => {
            now.has(x.path) ? now.delete(x.path) : now.add(x.path);
            b.classList.toggle("on", now.has(x.path)); b.setAttribute("aria-checked", String(now.has(x.path))); count();
          } }, h("img", { src: url("thumb", { path: x.path, s: 256, m: x.modified }), alt: "", loading: "lazy", draggable: "false" }), h("span", { class: "ptick" }, icon("check", 16, 0)));
          b.querySelector("img").addEventListener("error", (ev) => ev.target.replaceWith(h("span", { class: "k-image pnone" }, icon("image", 26, 0.3))));
          grid.append(b);
        });
        at += 150;
      };
      box.addEventListener("scroll", () => { if (at < all.length && box.scrollTop + box.clientHeight > box.scrollHeight - 600) more(); });
      more();
      const sub = h("div", { class: "muted", style: { fontSize: "14px" } });
      const count = () => (sub.textContent = t("{n} photos", { n: now.size }));
      count();
      return [sheetTitle(t("Photos in {name}", { name: a.name })), sub, box, btn(t("Done"), async () => {
        const add = [...now].filter((p) => !was.has(p)).reverse(), out = [...was].filter((p) => !now.has(p));
        close();
        try {
          if (add.length) await post(`albums/${id}/items`, { paths: add, on: true });
          if (out.length) await post(`albums/${id}/items`, { paths: out, on: false });
          if (add.length || out.length) load();
        } catch (e) { fail(e); }
      }, "primary big", "check")];
    });
  }

  async function load() {
    try {
      const r = await get(`albums/${id}`);
      if (gone) return;
      // In the order they were taken, like a photo album.
      a = { ...r, items: prepare(r.items).reverse() };
      draw();
    } catch (e) { if (!gone) { fail(e); go("collection/photos", { replace: true }); } }
  }
  draw();
  load();
  return { el: root, cleanup: () => { gone = true; } };
}
