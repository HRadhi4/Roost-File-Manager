// The log viewer: newest lines at the bottom, errors and warnings in colour, and new lines as they are written.
import { get } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, ibtn, btn, chip } from "../ui.js";
import { S } from "../state.js";
import { go, isTablet, backBtn, goBack } from "../main.js";
import { guarded, fail, download, isPeek, prettyPath } from "../actions.js";
import { pageMenu } from "../help.js";
import { parentOf } from "../state.js";

const MAX = 6000; // messages kept on screen
const STAMP = /^\s*\[?(\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(?:[.,]\d+)?(?:Z|[+-]\d\d:?\d\d)?|\d\d:\d\d:\d\d(?:[.,]\d+)?)\]?\s*/;
const LEVELS = [["error", /\b(ERROR|CRITICAL|FATAL|Error|error:|SEVERE)\b/], ["warn", /\b(WARN|WARNING|Warning|warning:)\b/], ["debug", /\b(DEBUG|TRACE|VERBOSE)\b/], ["info", /\b(INFO|NOTICE)\b/]];

/** Lines → messages. A line that doesn't start a new entry (like the steps of an error) belongs to the one above. */
export function messages(text, last = null) {
  const out = [];
  let cur = last;
  for (const raw of text.split(/\r?\n/)) {
    // Colour codes meant for a terminal are left out.
    const line = raw.replace(/\u001b\[[0-9;]*[A-Za-z]/g, "");
    if (!line.trim()) continue;
    const m = STAMP.exec(line);
    // The level is looked for near the start, so an "error" somewhere in the words doesn't count.
    const start = line.slice(m ? m[0].length : 0, (m ? m[0].length : 0) + 24);
    const lvl = LEVELS.find(([, re]) => re.test(start))?.[0];
    if (!m && !lvl && cur && (cur.stamped || /^\s/.test(line))) { cur.more.push(line); cur.dirty = true; continue; }
    cur = { time: m ? m[1] : "", level: lvl || "", text: line.slice(m ? m[0].length : 0), more: [], stamped: !!m };
    out.push(cur);
  }
  return out;
}

export function logViewer(e) {
  const root = h("div", { class: "screen" });
  const st = { list: [], start: 0, end: 0, filter: "all", find: "", live: !isPeek(e.path), open: new Set(), tail: "" };
  let timer = null, gone = false;
  const area = h("div", { class: "logbox", dir: "ltr", role: "log", tabindex: "0" });
  const chips = h("div", { class: "row-flex wrap", style: { gap: "8px" } });
  const older = btn(t("Show older lines"), loadOlder, "sm", "arrow-up");
  const jump = h("button", { class: "logjump", hidden: true, onclick: () => { toEnd(); } }, icon("chevron-down", 18, 0), t("Newest"));
  const find = h("input", { placeholder: t("Find in this log"), "aria-label": t("Find in this log"), oninput: () => { st.find = find.value.trim().toLowerCase(); draw(true); } });
  const atEnd = () => area.scrollHeight - area.scrollTop - area.clientHeight < 60;
  const toEnd = () => { area.scrollTop = area.scrollHeight; jump.hidden = true; };
  area.addEventListener("scroll", () => { if (atEnd()) jump.hidden = true; }, { passive: true });

  const pass = (m) => (st.filter === "all" || m.level === st.filter) && (!st.find || (m.time + " " + m.text + "\n" + m.more.join("\n")).toLowerCase().includes(st.find));
  function mark(s) {
    if (!st.find) return s;
    const out = [], low = s.toLowerCase();
    // Some letters change length in lower case; then the words show without the marking.
    if (low.length !== s.length) return s;
    let i = 0, k;
    while ((k = low.indexOf(st.find, i)) >= 0) { out.push(s.slice(i, k), h("mark", null, s.slice(k, k + st.find.length))); i = k + st.find.length; }
    out.push(s.slice(i));
    return out;
  }
  function row(m) {
    const hit = st.find && m.more.some((x) => x.toLowerCase().includes(st.find));
    const open = st.open.has(m) || hit;
    const el = h("div", { class: `logrow ${m.level}${m.more.length ? " has" : ""}` },
      h("span", { class: "lt" }, m.time.replace("T", " ").replace(/[.,]\d+.*$/, "")),
      h("span", { class: "lm" }, mark(m.text), m.more.length ? h("button", { class: "lmore", "aria-expanded": String(!!open), onclick: () => { st.open.has(m) ? st.open.delete(m) : st.open.add(m); el.replaceWith(row(m)); } }, open ? t("Show less") : t("{n} more lines", { n: m.more.length })) : null,
        open ? h("pre", null, m.more.flatMap((x, i) => [i ? "\n" : "", mark(x)])) : null));
    m.el = el; m.dirty = false;
    return el;
  }
  function drawChips() {
    const n = (l) => st.list.filter((m) => m.level === l).length;
    const errs = n("error"), warns = n("warn");
    chips.replaceChildren(
      chip(t("All"), st.filter === "all", () => { st.filter = "all"; draw(true); }, null, "sm"),
      chip(t("Errors ({n})", { n: errs }), st.filter === "error", () => { st.filter = "error"; draw(true); }, null, "sm logerr"),
      chip(t("Warnings ({n})", { n: warns }), st.filter === "warn", () => { st.filter = "warn"; draw(true); }, null, "sm logwarn"),
      isPeek(e.path) ? null : chip(t("Live"), st.live, () => { st.live = !st.live; drawChips(); if (st.live) { toEnd(); tick(); } }, st.live ? "pause" : "play", "sm"));
  }
  function draw(end = false) {
    drawChips();
    const show = st.list.filter(pass);
    older.hidden = st.start === 0;
    area.replaceChildren(h("div", { class: "logolder" }, older), ...show.map(row), show.length ? null : h("div", { class: "empty", dir: "auto" }, !st.list.length ? t("This log is empty.") : st.find ? t("Nothing found in the lines shown.") : st.filter === "error" ? t("No errors in the lines shown.") : t("No warnings in the lines shown.")));
    if (end) toEnd();
  }
  // A half-written last line waits for its end, so it is never cut in two.
  function take(text) {
    text = st.tail + text;
    const i = text.lastIndexOf("\n");
    st.tail = text.slice(i + 1);
    return text.slice(0, i + 1);
  }
  async function first() {
    const r = await guarded(() => get("log", { path: e.path }));
    if (!r) return goBack();
    Object.assign(st, { start: r.start, end: r.end, tail: "" });
    st.list = messages(r.text);
    draw(true);
    tick();
  }
  async function loadOlder() {
    older.disabled = true;
    try {
      const r = await get("log", { path: e.path, before: st.start });
      const was = area.scrollHeight - area.scrollTop;
      st.list = [...messages(r.text), ...st.list];
      st.start = r.start;
      draw();
      area.scrollTop = area.scrollHeight - was;
    } catch (x) { fail(x); }
    older.disabled = false;
  }
  async function tick() {
    clearTimeout(timer);
    if (gone || !st.live) return;
    if (!document.hidden) {
      try {
        const r = await get("log", { path: e.path, from: st.end });
        if (gone || !st.live) return;
        if (r.again) { Object.assign(st, { start: r.start, end: r.end, tail: "" }); st.list = messages(r.text); draw(true); }
        else if (r.end > st.end) {
          st.end = r.end;
          const last = st.list[st.list.length - 1] || null;
          const stay = atEnd();
          const fresh = messages(take(r.text), last);
          if (last?.dirty && last.el?.isConnected) last.el.replaceWith(row(last));
          st.list.push(...fresh);
          if (st.list.length > MAX) { st.list.slice(0, st.list.length - MAX).forEach((m) => m.el?.remove()); st.list = st.list.slice(-MAX); }
          const show = fresh.filter(pass);
          if (show.length) { area.querySelector(":scope > .empty")?.remove(); area.append(...show.map(row)); }
          drawChips();
          if (stay) toEnd(); else if (show.length) jump.hidden = false;
        }
      } catch {}
    }
    timer = setTimeout(tick, 2000);
  }
  const tablet = isTablet();
  root.append(
    h("div", { class: "pad" }, h("div", { class: "row-flex head" }, backBtn(),
      h("div", { class: "grow ttl" }, h("h1", { class: "title small nm", title: e.name, "data-name": e.name }, e.name), h("span", { class: "muted" }, prettyPath(parentOf(e.path)))),
      ibtn(t("Download"), "download", () => download(e.path)),
      pageMenu("log", [e.editable ? { label: t("Open in the code editor"), icon: "file-code", run: () => go(`edit/${e.path}`, { replace: true }) } : null])),
    tablet ? h("div", { class: "row-flex", style: { gap: "12px" } }, h("div", { class: "grow" }, chips), h("label", { class: "search", style: { width: "300px" } }, icon("search", 20), find))
      : [h("label", { class: "search" }, icon("search", 20), find), chips]),
    h("div", { class: "logwrap", style: { padding: tablet ? "14px 28px 20px" : "0 12px 14px" } }, area, jump));
  drawChips();
  area.replaceChildren(h("div", { class: "empty" }, t("Opening…")));
  first().catch((x) => area.replaceChildren(h("div", { class: "empty", dir: "auto" }, icon("warning", 48, 0.3), t(x.message))));
  return { el: root, cleanup: () => { gone = true; clearTimeout(timer); } };
}
