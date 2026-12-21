// Search results (the Search mockup): names and words inside files, with quick filters.
import { get } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, ibtn, chip, tile, bytes } from "../ui.js";
import { tabbar, go } from "../main.js";
import { openEntry, prettyPath, moreSheet } from "../actions.js";
import { pageMenu } from "../help.js";

const FILTERS = [["all", "All"], ["image", "Pictures"], ["drawing", "Drawings"], ["document", "Documents"], ["big", "Big files"], ["week", "This week"]];

function marked(text, q) {
  const i = text.toLowerCase().indexOf(q.toLowerCase());
  if (i < 0 || !q) return text;
  return [text.slice(0, i), h("mark", null, text.slice(i, i + q.length)), text.slice(i + q.length)];
}

let holdT = 0, held = false;
export function searchScreen(tail) {
  const [qRaw, withinRaw] = tail.split("?");
  const st = { q: decodeURIComponent(qRaw || ""), within: decodeURIComponent(withinRaw || ""), filter: "all", res: null, error: null };
  const root = h("div", { class: "screen" });
  let ctrl;
  const input = h("input", { value: st.q, placeholder: t("Search files and folders"), "aria-label": t("Search"), enterkeyhint: "search" });
  let timer;
  input.addEventListener("input", () => { clearTimeout(timer); timer = setTimeout(() => { st.q = input.value.trim(); run(); }, 350); });
  input.addEventListener("keydown", (e) => e.key === "Enter" && (st.q = input.value.trim(), run()));

  async function run() {
    ctrl?.abort();
    if (st.q.length < 2) { st.res = null; return draw(); }
    ctrl = new AbortController();
    st.res = "busy";
    draw();
    try {
      st.res = await get("search", { q: st.q, filter: st.filter, within: st.within || undefined });
      st.error = null;
    } catch (e) {
      if (e.name === "AbortError") return;
      st.error = e;
      st.res = null;
    }
    draw();
  }

  const filters = h("div", { class: "row-flex wrap", style: { gap: "8px" } });
  const body = h("div", { class: "scroll" });

  function draw() {
    filters.replaceChildren(...FILTERS.map(([v, l]) => chip(t(l), st.filter === v, () => { st.filter = v; run(); }, null, "sm")));
    if (st.error) return body.replaceChildren(h("div", { class: "empty" }, t(st.error.message)));
    if (st.res === "busy") return body.replaceChildren(h("div", { class: "empty" }, t("Looking…")));
    if (!st.res) return body.replaceChildren(h("div", { class: "empty" }, h("div", { class: "big" }, icon("search", 48, 0.3)), t("Type at least two letters.")));
    const r = st.res;
    body.replaceChildren(
      h("div", { class: "muted", style: { fontSize: "13px", padding: "0 20px 6px" } },
        r.results.length ? t("{n} found in {places} · names and words inside files", { n: r.results.length + (r.truncated ? "+" : ""), places: r.places.join(", ") }) : t("Nothing found.")),
      h("div", { class: "rows", style: { marginTop: 0 } }, r.results.map((e) => [
        h("div", { class: "frow", onclick: () => { if (!held) openEntry(e); held = false; }, oncontextmenu: (ev) => { ev.preventDefault(); moreSheet(e, e.where); },
          // Press and hold shows everything you can do with it, as in the folders.
          onpointerdown: () => { clearTimeout(holdT); holdT = setTimeout(() => { held = true; moreSheet(e, e.where); }, 500); },
          onpointerup: () => clearTimeout(holdT), onpointercancel: () => clearTimeout(holdT), onpointermove: (ev) => { if (Math.abs(ev.movementY) > 4) clearTimeout(holdT); } }, tile(e.kind),
          h("div", { class: "grow" }, h("div", { class: "name" }, marked(e.name, st.q)),
            h("div", { class: "meta" }, e.line ? t("{where} · found inside, line {n}", { where: prettyPath(e.where), n: e.line }) : `${prettyPath(e.where)}${e.dir ? "" : " · " + bytes(e.size)}`)),),
        e.snippet ? h("div", { class: "snippet" }, marked(e.snippet, st.q)) : null,
      ])));
  }

  root.append(
    h("div", { class: "pad", style: { paddingBottom: "12px" } },
      h("div", { class: "row-flex head" }, ibtn(t("Back"), "arrow-left", () => history.back(), { class: "bare" }), h("label", { class: "search grow" }, icon("search", 20), input), pageMenu("search")),
      st.within ? h("div", { class: "row-flex muted", style: { fontSize: "13px" } }, t("Only in {where}", { where: prettyPath(st.within) }), h("a", { href: "#", onclick: (e) => { e.preventDefault(); st.within = ""; e.target.parentElement.remove(); run(); } }, t("Search everywhere"))) : null,
      filters),
    body, tabbar("files"));
  draw();
  run();
  setTimeout(() => input.focus(), 50);
  return { el: root, cleanup: () => ctrl?.abort() };
}
