// Everything opened or edited lately.
import { t } from "../i18n.js";
import { get } from "../api.js";
import { h, tile, ago, btn, hold, heldNow } from "../ui.js";
import { S, changed } from "../state.js";
import { tabbar, savePrefs, backBtn } from "../main.js";
import { pageMenu, networkFolderGuide } from "../help.js";
import { prettyPath, moreSheet, fail } from "../actions.js";
import { openRecent } from "./home.js";

export function recentScreen() {
  const list = S.prefs.recent || [];
  const kind = (p) => ({ yaml: "code", yml: "code", json: "code", jpg: "image", jpeg: "image", png: "image", mp4: "video", mp3: "sound", zip: "zip", pdf: "pdf", dwg: "drawing" }[p.toLowerCase().split(".").pop()] || "file");
  const root = h("div", { class: "screen" },
    h("div", { class: "pad" }, h("div", { class: "row-flex head" }, backBtn(), h("h1", { class: "title small grow" }, t("Recent")), pageMenu("recent"), list.length ? btn(t("Clear"), () => savePrefs({ recent: [] }).then(changed), "sm") : null)),
    h("div", { class: "scroll" }, h("div", { class: "rows" },
      list.length ? list.map((r) => h("div", { class: "frow", onclick: () => { if (!heldNow()) openRecent(r.path); }, ...hold(() => get("entry", { path: r.path }).then((e) => moreSheet({ ...e, path: r.path }, "")).catch(fail)) }, tile(kind(r.path)),
        h("div", { class: "grow" }, h("div", { class: "name" }, r.path.split("/").pop()), h("div", { class: "meta" }, `${prettyPath(r.path.split("/").slice(0, -1).join("/"))} · ${t(r.what)} ${ago(r.at)}`))))
        : h("div", { class: "empty" }, t("Files you open will show here.")))),
    tabbar("recent"));
  return { el: root };
}
