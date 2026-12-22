// Find and replace in every file and dashboard at once. It shows every place first; what is changed can be undone.
import { get, post } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, btn, toggle, tile, toast } from "../ui.js";
import { S, parentOf } from "../state.js";
import { go, tabbar, isTablet, backBtn } from "../main.js";
import { errMsg, fail, prettyPath, setRow } from "../actions.js";
import { pageMenu } from "../help.js";

// What was typed and found, so looking into one of the files and coming back keeps it.
const kept = { find: "", replace: "", whole: true, within: null, res: null, off: new Set(), done: null };

/** Which files to give to Home Assistant to load again: one call for everything when any of them needs it. */
export function toReload(paths) {
  const y = paths.filter((p) => /^config\/.*\.ya?ml$/i.test(p) && !/^config\/(\.storage|custom_components)\//.test(p));
  const own = ["config/automations.yaml", "config/scripts.yaml", "config/scenes.yaml", "config/groups.yaml"];
  const rest = y.filter((p) => !own.includes(p) && !p.startsWith("config/themes/"));
  const theme = y.find((p) => p.startsWith("config/themes/"));
  return [...(rest.length ? [rest[0]] : y.filter((p) => own.includes(p))), ...(theme ? [theme] : [])];
}

export function replaceScreen(within) {
  const st = kept;
  if (st.within !== within) Object.assign(st, { within, res: null, done: null, off: new Set() });
  const root = h("div", { class: "screen" });
  const tablet = isTablet();
  let busy = false, gone = false;

  const field = (key, label) => {
    const list = h("div", { class: "suggest" });
    let timer = 0;
    const input = h("input", { value: st[key], "aria-label": label, autocomplete: "off", autocapitalize: "off", autocorrect: "off", spellcheck: "false", maxlength: "300", dir: "auto",
      oninput: () => {
        st[key] = input.value;
        // Other words: the old list no longer fits them.
        if (st.res || st.done) { st.res = st.done = null; body.replaceChildren(); bar.replaceChildren(); }
        clearTimeout(timer);
        const q = input.value.trim();
        if (q.length < 2) return list.replaceChildren();
        timer = setTimeout(async () => {
          const r = await get("entities", { q }).catch(() => ({ entities: [] }));
          if (gone || input.value.trim() !== q || document.activeElement !== input) return;
          list.replaceChildren(...r.entities.filter((e) => e.id !== q).slice(0, 4).map((e) => h("button", { class: "sugg", onpointerdown: (ev) => ev.preventDefault(), onclick: () => { input.value = st[key] = e.id; list.replaceChildren(); } },
            h("span", { class: "sid", dir: "ltr" }, e.id), e.name ? h("span", { class: "muted" }, e.name) : null)));
        }, 250);
      },
      onblur: () => setTimeout(() => list.replaceChildren(), 150),
      onkeydown: (e) => { if (e.key === "Enter") { list.replaceChildren(); look(); } } });
    return h("div", { class: "field flex", style: { position: "relative" } }, h("span", null, label), input, list);
  };

  const body = h("div", { style: { display: "flex", flexDirection: "column", gap: "12px" } });
  const bar = h("div", { class: "donebar" });
  const findB = btn(t("Find"), () => look(), "primary big findb", "search");

  async function look() {
    if (busy) return;
    if (st.find.trim().length < 2) return toast(t("Type at least two letters to look for."), { bad: true });
    busy = true;
    findB.disabled = true;
    st.done = null;
    bar.replaceChildren();
    body.replaceChildren(h("div", { class: "empty" }, t("Looking through your folders…")));
    try {
      st.res = await post("replace/find", { find: st.find, whole: st.whole, within });
      st.off = new Set();
    } catch (e) { st.res = null; body.replaceChildren(h("div", { class: "note bad" }, icon("warning", 18), errMsg(e))); }
    busy = false;
    findB.disabled = false;
    if (!gone && st.res) draw();
  }

  /** Long names like light.living_room break after a dot or an underscore, never inside a word. */
  const soft = (s) => s.split(/(?<=[._/])/).flatMap((x, i) => (i ? [h("wbr"), x] : [x]));

  /** The words that change: the old ones crossed out, the new ones after them. */
  function mark(text) {
    const word = (c) => c !== undefined && /[\p{L}\p{N}_]/u.test(c);
    const out = [];
    const f = st.find;
    let at = 0, i;
    while ((i = text.indexOf(f, at)) >= 0) {
      const end = i + f.length;
      if (st.whole && ((word(f[0]) && word(text[i - 1])) || (word(f[f.length - 1]) && word(text[end])))) { out.push(...soft(text.slice(at, i + 1))); at = i + 1; continue; }
      out.push(...soft(text.slice(at, i)), h("del", null, soft(f)), st.replace ? [h("wbr"), h("ins", null, soft(st.replace))] : null);
      at = end;
    }
    return [...out, ...soft(text.slice(at))];
  }

  function group(key, name, sub, count, lines, ic, open) {
    const on = !st.off.has(key);
    const box = h("button", { class: "tickbox" + (on ? " on" : ""), role: "checkbox", "aria-checked": String(on), "aria-label": name, onclick: () => { on ? st.off.add(key) : st.off.delete(key); draw(); } }, on ? icon("check", 16, 0) : null);
    return h("section", { class: "card rgroup" + (on ? "" : " dim") },
      h("div", { class: "row-flex", style: { gap: "12px" } }, box, tile(ic === "board" ? "folder" : ic, 40, 20, ic === "board" ? "grid" : null),
        h("button", { class: "grow rname", onclick: open, disabled: !open }, h("b", null, name), h("span", { class: "muted" }, sub)), h("span", { class: "badge" }, String(count))),
      h("div", { class: "rlines", dir: "ltr" }, lines.map((l) => h("div", { class: "rline" }, l.n ? h("i", null, String(l.n)) : null, h("code", null, mark(l.text ?? l)))),
        count > lines.length ? h("div", { class: "muted rmore" }, "…") : null));
  }

  function draw() {
    if (st.done) return drawDone();
    if (!st.res) { body.replaceChildren(); bar.replaceChildren(); return; }
    const { files, dashboards, elsewhere, complete, dashboards_read } = st.res;
    const all = [...files.map((f) => ["f:" + f.path, f.count]), ...dashboards.map((d) => ["d:" + d.id, d.count])];
    const on = all.filter(([k]) => !st.off.has(k));
    const total = all.reduce((n, x) => n + x[1], 0);
    body.replaceChildren(
      !all.length ? h("div", { class: "empty" }, t("Nothing found."))
        : h("h2", { class: "sub" }, t("Found {n} times in {files}", { n: total, files: t("{n} files", { n: all.length }) })),
      complete ? null : h("div", { class: "note warn" }, icon("info", 18), t("There was too much to look through, so this list isn't complete. Open a folder and look from its menu.")),
      dashboards_read || !S.me.user.admin || (within && within !== "config") ? null : h("div", { class: "note warn" }, icon("info", 18), t("Home Assistant didn't answer, so dashboards are not in this list.")),
      dashboards.map((d) => group("d:" + d.id, d.title, t("Dashboard"), d.count, d.lines, "board", null)),
      files.map((f) => group("f:" + f.path, f.name, prettyPath(parentOf(f.path)), f.count, f.lines, f.kind, () => go(`edit/${f.path}`))),
      elsewhere.length ? h("div", { class: "note warn" }, icon("info", 18), h("span", null, t("Also in Home Assistant's own settings. Change it there: {list}", { list: [...new Set(elsewhere.map((x) => t(x.name)))].join(", ") }))) : null);
    bar.replaceChildren(on.length ? btn(st.replace ? t("Replace in {n} files", { n: on.length }) : t("Remove from {n} files", { n: on.length }), apply, "primary big", "swap") : null);
  }

  async function apply() {
    if (busy) return;
    if (st.find === st.replace) return toast(t("The new words are the same as the old ones."), { bad: true });
    busy = true;
    const b = bar.querySelector("button");
    b.disabled = true;
    try {
      const pick = (p, l, k) => l.filter((x) => !st.off.has(p + x[k])).map((x) => x[k]);
      st.done = await post("replace/apply", { find: st.find, replace: st.replace, whole: st.whole, files: pick("f:", st.res.files, "path"), dashboards: pick("d:", st.res.dashboards, "id") });
      st.res = null;
    } catch (e) { fail(e); b.disabled = false; }
    busy = false;
    if (!gone) draw();
  }

  function drawDone() {
    const d = st.done;
    const again = d.undone ? [] : toReload(d.files || []);
    bar.replaceChildren();
    body.replaceChildren(
      h("section", { class: "card", style: { gap: "14px" } },
        h("div", { class: "row-flex", style: { gap: "12px" } }, tile(d.changed || d.undone ? "zip" : "lock", 44, 22, d.undone ? "undo" : d.changed ? "check" : "info"),
          h("div", { class: "grow", style: { fontWeight: 600, fontSize: "16px" } }, d.undone ? t("Everything is back as it was.") : d.changed ? t("Changed {n} times in {files}", { n: d.count, files: t("{n} files", { n: d.changed }) }) : t("Nothing was changed."))),
        h("div", { class: "row-flex wrap", style: { gap: "10px" } },
          d.undo ? btn(t("Undo"), undo, "", "undo") : null,
          again.length && S.me.user.admin ? btn(t("Use it in Home Assistant"), async () => { try { for (const p of again) await post("editor/reload", { path: p }); toast(t("Done. Home Assistant is using the new version.")); } catch (e) { fail(e); } }, "primary", "refresh") : null)),
      d.skipped.length ? h("section", { class: "card", style: { gap: "10px" } }, h("h2", { class: "sub" }, t("Left as they were")),
        d.skipped.map((x) => h("div", { style: { display: "flex", flexDirection: "column", gap: "2px" } }, h("b", { style: { overflowWrap: "anywhere" } }, x.name.includes("/") ? prettyPath(x.name) : x.name), h("span", { class: "muted", style: { fontSize: "13px" } }, t(x.why))))) : null);
  }
  async function undo() {
    try { const r = await post("replace/undo", { id: st.done.undo }); st.done = { undone: r.back > 0 && !r.skipped.length, changed: 0, count: 0, skipped: r.skipped }; if (!gone) draw(); if (r.back && r.skipped.length) toast(t("{n} files are back as they were.", { n: r.back })); } catch (e) { fail(e); }
  }

  root.append(
    h("div", { class: "pad" }, h("div", { class: "row-flex head" }, backBtn(),
      h("div", { class: "grow ttl" }, h("h1", { class: "title small" }, t("Find and replace")), h("div", { class: "muted" }, within ? prettyPath(within) : t("All your places"))), pageMenu("replace"))),
    h("div", { class: "scroll", style: { padding: tablet ? "4px 28px 120px" : "4px 20px 110px", display: "flex", flexDirection: "column", gap: "16px" } },
      h("section", { class: "card", style: { gap: "14px", overflow: "visible" } },
        h("div", { style: { display: "flex", flexDirection: tablet ? "row" : "column", gap: "12px" } }, field("find", t("Find")), field("replace", t("Replace with"))),
        setRow(t("Whole words only"), null, toggle(st.whole, t("Whole words only"), (v) => { st.whole = v; if (st.res) look(); })),
        findB),
      body, bar),
    tabbar("files"));
  draw();
  return { el: root, cleanup: () => { gone = true; } };
}
