// The clean-up helper: things in Home Assistant's folder that nothing seems to use. You tick what goes to the bin.
import { post, url } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, btn, tile, swap, bytes } from "../ui.js";
import { S, nameOf, parentOf } from "../state.js";
import { go, tabbar, isTablet, backBtn } from "../main.js";
import { errMsg, prettyPath, openEntry, deletePaths } from "../actions.js";
import { pageMenu } from "../help.js";

const SHOWN = 12;
let seen = null;

export function cleanupScreen() {
  const root = h("div", { class: "screen" });
  const tablet = isTablet();
  const picked = new Set();
  const open = new Set();
  let gone = false, bad = null;
  const names = { pictures: t("Pictures nothing uses"), integrations: t("Integrations that aren't running"), cards: t("Dashboard cards nothing uses"), leftovers: t("Old copies left behind") };
  const icons = { pictures: "image", integrations: "folder", cards: "folder", leftovers: "file" };

  const row = (x) => {
    const on = picked.has(x.path);
    const flip = () => { on ? picked.delete(x.path) : picked.add(x.path); draw(); };
    return h("div", { class: "row-flex crow" },
      x.hacs ? h("span", { class: "tickbox off", "aria-hidden": "true" }) : h("button", { class: "tickbox" + (on ? " on" : ""), role: "checkbox", "aria-checked": String(on), "aria-label": x.name, onclick: flip }, on ? icon("check", 16, 0) : null),
      h("button", { class: "grow crowmain", onclick: () => (x.dir ? go(`files/${x.path}`) : openEntry({ ...x, name: nameOf(x.path) })) },
        x.kind === "image" ? h("img", { class: "cthumb", src: url("thumb", { path: x.path, s: 96, m: x.modified }), alt: "", loading: "lazy" }) : tile(x.kind, 40, 20),
        h("span", { class: "grow", style: { display: "flex", flexDirection: "column", gap: "2px", minWidth: 0 } }, h("b", { style: { overflowWrap: "anywhere" } }, x.name),
          h("span", { class: "muted" }, x.hacs ? t("Remove it in HACS") : prettyPath(parentOf(x.path)))),
        h("span", { class: "muted", style: { whiteSpace: "nowrap" } }, bytes(x.size))));
  };

  function section(s) {
    const can = s.items.filter((x) => !x.hacs);
    const all = can.length > 0 && can.every((x) => picked.has(x.path));
    const list = open.has(s.id) ? s.items : s.items.slice(0, SHOWN);
    return h("section", { class: "card", style: { gap: "8px" } },
      h("div", { class: "row-flex", style: { gap: "12px" } }, tile(s.id === "pictures" ? "image" : "folder", 40, 20, icons[s.id]),
        h("div", { class: "grow" }, h("div", { style: { fontWeight: 600, fontSize: "16px" } }, names[s.id]), h("div", { class: "muted", style: { fontSize: "13px" } }, t("{n} items · {size}", { n: s.count, size: bytes(s.size) }))),
        can.length > 1 ? h("button", { class: "linkbtn", onclick: () => { can.forEach((x) => (all ? picked.delete(x.path) : picked.add(x.path))); draw(); } }, all ? t("Select none") : t("Select all")) : null),
      list.map(row),
      s.items.length > list.length ? btn(t("Show all"), () => { open.add(s.id); draw(); }, "sm") : null);
  }

  function draw() {
    const list = seen?.sections.filter((s) => s.count) || [];
    const items = list.flatMap((s) => s.items);
    for (const p of [...picked]) if (!items.some((x) => x.path === p)) picked.delete(p);
    const size = items.filter((x) => picked.has(x.path)).reduce((n, x) => n + x.size, 0);
    swap(root,
      h("div", { class: "pad" }, h("div", { class: "row-flex head" }, backBtn(),
        h("div", { class: "grow ttl" }, h("h1", { class: "title small" }, t("Clean-up helper")), h("div", { class: "muted" }, seen ? t("{n} items", { n: list.reduce((n, s) => n + s.count, 0) }) : t("Looking…"))), pageMenu("cleanup"))),
      h("div", { class: "scroll", style: { padding: tablet ? "4px 28px 120px" : "4px 20px 110px", display: "flex", flexDirection: "column", gap: "16px" } },
        bad ? h("div", { class: "note bad" }, icon("warning", 18), bad) : !seen ? h("div", { class: "empty" }, t("Looking through your folders…")) : null,
        seen && !seen.home_assistant ? h("div", { class: "note warn" }, icon("info", 18), t("Home Assistant didn't answer, so integrations are not in this list.")) : null,
        seen && !list.length ? h("div", { class: "empty" }, h("div", { class: "big" }, icon("check", 48, 0.3)), t("Nothing to clean up.")) : null,
        list.length ? h("div", { class: "note warn" }, icon("info", 18), t("No file or dashboard mentions these. Something outside Home Assistant still may, so look before you delete.")) : null,
        list.map(section),
        picked.size ? h("div", { class: "donebar" }, btn(S.me.bin_enabled ? t("Move {n} items to the bin · {size}", { n: picked.size, size: bytes(size) }) : t("Delete for good"), () => deletePaths([...picked]), "primary big", "bin")) : null),
      tabbar("files"));
  }

  draw();
  post("cleanup", {}).then((r) => { seen = r; if (!gone) draw(); }).catch((e) => { bad = errMsg(e); if (!gone) draw(); });
  return { el: root, cleanup: () => { gone = true; } };
}
