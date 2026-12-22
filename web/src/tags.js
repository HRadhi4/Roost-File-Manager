// Tags: a name and a colour on files and folders, to group them your own way (just for you).
import { get, post, del } from "./api.js";
import { t } from "./i18n.js";
import { h, icon, btn, sheet, sheetTitle, toast, ask } from "./ui.js";
import { S, changed, nameOf } from "./state.js";
import { fail } from "./actions.js";

export const COLORS = [["red", "Red"], ["orange", "Orange"], ["yellow", "Yellow"], ["green", "Green"], ["blue", "Blue"], ["purple", "Purple"], ["grey", "Grey"]];
const colorName = (c) => ({ red: t("Red"), orange: t("Orange"), yellow: t("Yellow"), green: t("Green"), blue: t("Blue"), purple: t("Purple"), grey: t("Grey") })[c];

export async function loadTags() {
  try { const b = await get("tags"); const was = JSON.stringify(S.tags); S.tags = b; return was !== JSON.stringify(b); } catch { return false; }
}
export const tagsOf = (path) => (S.tags.files[path] || []).map((id) => S.tags.tags.find((x) => x.id === id)).filter(Boolean);

export const dot = (color, size = 10) => h("span", { class: `tdot t-${color}`, style: { width: size + "px", height: size + "px" }, "aria-hidden": "true" });
/** The small coloured dots beside a file's name. */
export function tagDots(path) {
  const list = tagsOf(path);
  return list.length ? h("span", { class: "tdots", title: list.map((x) => x.name).join(", "), role: "img", "aria-label": t("Tags: {names}", { names: list.map((x) => x.name).join(", ") }) }, list.slice(0, 4).map((x) => dot(x.color))) : null;
}

/** Make a tag, or change one's name and colour. */
export function editTag(tag, done) {
  const st = { color: tag?.color || COLORS.find(([c]) => !S.tags.tags.some((x) => x.color === c))?.[0] || "blue" };
  sheet((close) => {
    const name = h("input", { value: tag?.name || "", maxlength: "40", "aria-label": t("Name"), autocomplete: "off" });
    const row = h("div", { class: "row-flex wrap", style: { gap: "6px" }, role: "radiogroup", "aria-label": t("Colour") });
    const draw = () => row.replaceChildren(...COLORS.map(([c]) => h("button", { class: "tcolor" + (st.color === c ? " on" : ""), role: "radio", "aria-checked": String(st.color === c), "aria-label": colorName(c), title: colorName(c), onclick: () => { st.color = c; draw(); } }, dot(c, 26))));
    draw();
    const ok = async () => {
      if (!name.value.trim()) return name.focus();
      try {
        const r = await post("tags", { id: tag?.id || "", name: name.value.trim(), color: st.color });
        S.tags = { tags: r.tags, files: r.files };
        close();
        if (done) await done(r.id); else changed();
      } catch (e) { fail(e); }
    };
    name.addEventListener("keydown", (e) => e.key === "Enter" && ok());
    return [sheetTitle(tag ? t("Change tag") : t("New tag")), h("label", { class: "field" }, t("Name"), name), row, btn(t("Save"), ok, "primary big", "save")];
  });
}

export async function deleteTag(tag) {
  const n = Object.values(S.tags.files).filter((ids) => ids.includes(tag.id)).length;
  if (!(await ask(t("Delete the tag {name}?", { name: tag.name }), n ? t("Your files stay. Only the tag is taken off them.") : null, [{ label: t("Delete"), value: true, cls: "danger" }, { label: t("Cancel"), value: false }]))) return false;
  try { S.tags = await del(`tags/${tag.id}`); changed(); return true; } catch (e) { fail(e); return false; }
}

/** Choose the tags of one or several files. */
export function tagSheet(paths) {
  if (!S.tags.tags.length) return editTag(null, (id) => put(id, true));
  async function put(id, on) {
    S.tags = await post("tags/set", { paths, tag: id, on });
    changed();
    if (on) { const tg = S.tags.tags.find((x) => x.id === id); toast(paths.length === 1 ? t("{name} is tagged {tag}.", { name: nameOf(paths[0]), tag: tg.name }) : t("{n} items are tagged {tag}.", { n: paths.length, tag: tg.name })); }
  }
  sheet((close, redraw) => [
    sheetTitle(t("Tags"), paths.length === 1 ? nameOf(paths[0]) : t("{n} items", { n: paths.length })),
    h("div", { class: "menulist" }, S.tags.tags.map((x) => {
      const on = paths.every((p) => (S.tags.files[p] || []).includes(x.id));
      return h("button", { class: "menurow", role: "menuitemcheckbox", "aria-checked": String(on), onclick: () => put(x.id, !on).then(redraw).catch(fail) }, dot(x.color, 18), h("span", { class: "grow" }, x.name), h("span", { class: "menutick" + (on ? " on" : "") }, on ? icon("check", 16, 0) : null));
    })),
    btn(t("New tag"), () => { close(); editTag(null, (id) => put(id, true)); }, "big", "plus"),
    btn(t("Done"), close, "primary big"),
  ]);
}
