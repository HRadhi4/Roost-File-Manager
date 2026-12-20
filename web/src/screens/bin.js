// Recycle bin (the Bin mockup).
import { get, post } from "../api.js";
import { t } from "../i18n.js";
import { h, btn, tile, bytes, ago, ask, toast, swap } from "../ui.js";
import { tabbar, backBtn } from "../main.js";
import { helpBtn, networkFolderGuide } from "../help.js";
import { fail, prettyPath } from "../actions.js";

// The last bin seen, shown straight away while it is checked again.
let lastBin = null;

export function binScreen() {
  const root = h("div", { class: "screen" });
  let data = lastBin;
  const draw = () => {
    const items = data?.items || [];
    swap(root,
      h("div", { class: "pad" },
        h("div", { class: "row-flex", style: { gap: "10px" } }, backBtn(), h("div", { class: "grow", style: { display: "flex", flexDirection: "column", gap: "2px" } }, h("h1", { class: "title small" }, t("Recycle bin")),
          h("span", { class: "muted", style: { fontSize: "13px" } }, t("Files stay {n} days, then go for good", { n: data?.days ?? 30 }))), helpBtn("bin")),
        data ? h("div", { style: { fontSize: "14px", fontWeight: 600 } }, (items.length === 1 ? t("1 item · {size}", { size: bytes(data.total) }) : t("{n} items · {size}", { n: items.length, size: bytes(data.total) }))) : null),
      h("div", { class: "scroll", style: { paddingBottom: "170px" } }, h("div", { class: "rows" },
        !data ? h("div", { class: "empty" }, t("Opening…"))
          : items.length ? items.map((i) => h("div", { class: "frow", style: { cursor: "default" } }, tile(i.kind),
            h("div", { class: "grow" }, h("div", { class: "name" }, i.name),
              h("div", { class: "meta" }, i.days_left <= 5 ? t("Deleted {when} · goes in {n} days", { when: ago(i.deleted_at), n: i.days_left }) : t("Deleted {when} · from {where}", { when: ago(i.deleted_at), where: prettyPath(i.from.split("/").slice(0, -1).join("/")) }))),
            btn(t("Restore"), () => restore([i.id]), "sm", "undo")))
            : h("div", { class: "empty" }, t("The bin is empty.")))),
      items.length ? h("div", { class: "row-flex", style: { position: "absolute", left: "20px", right: "20px", bottom: "96px", gap: "8px" } },
        btn(t("Restore all"), () => restore(null), "big flex", "undo"),
        btn(t("Empty bin"), async () => {
          const ok = await ask(t("Empty the bin?"), t("These {n} items will be gone for good.", { n: items.length }), [{ label: t("Empty bin"), value: true, cls: "danger", icon: "bin" }, { label: t("Cancel"), value: false }]);
          if (ok) post("bin/empty", { all: true }).then(load).catch(fail);
        }, "big flex danger", "bin")) : null,
      tabbar("bin"));
  };
  const restore = (ids) => post("bin/restore", ids ? { ids } : { all: true }).then((r) => { toast(t("{n} put back.", { n: r.restored.length })); load(); }).catch(fail);
  const load = () => get("bin").then((d) => { const same = data && JSON.stringify(data) === JSON.stringify(d); data = lastBin = d; if (!same) draw(); }).catch(fail);
  draw();
  load();
  return { el: root };
}
