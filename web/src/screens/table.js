// Tables: Excel sheets (to look at) and CSV files (to look at and change). Sort by a column, find words, and for CSV
// tap a cell to change it. Only the cells you change are rewritten; the rest of the file stays exactly as it was.
import { get, post } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, btn, ask, toast } from "../ui.js";
import { S, canEdit } from "../state.js";
import { guarded, fail, isPeek, again } from "../actions.js";

const PAGE = 1000;
const MAX_COLS = 100;
export const colName = (n) => { let s = ""; n++; while (n > 0) { const m = (n - 1) % 26; s = String.fromCharCode(65 + m) + s; n = Math.floor((n - 1) / 26); } return s; };

/** A number as people write it: 1,200.50 · 1.200,50 · 1,50 · -3 · 12%. undefined when it isn't one. */
export function numberOf(s) {
  s = String(s).trim().replace(/[\s\u00a0\u202f']/g, "").replace(/%$/, "");
  if (!/^[-+]?[\d.,]*\d$/.test(s)) return undefined;
  const c = s.lastIndexOf(","), d = s.lastIndexOf(".");
  if (c >= 0 && d >= 0) s = c > d ? s.replace(/\./g, "").replace(",", ".") : s.replace(/,/g, "");
  else if (c >= 0) s = /^[-+]?\d{1,3}(,\d{3})+$/.test(s) ? s.replace(/,/g, "") : s.split(",").length === 2 ? s.replace(",", ".") : "x";
  else if (s.split(".").length > 2) s = /^[-+]?\d{1,3}(\.\d{3})+$/.test(s) ? s.replace(/\./g, "") : "x";
  const n = Number(s);
  return Number.isNaN(n) ? undefined : n;
}

/** The first row holds titles when every cell in it is filled with different words, not numbers. */
function hasTitles(rows, cols) {
  const r = rows[0];
  if (!r || rows.length < 2 || cols < 2) return false;
  const v = Array.from({ length: cols }, (_, i) => r[i]?.val ?? "");
  return v.every((x) => x !== "" && numberOf(x) === undefined) && new Set(v).size === v.length;
}

/**
 * Draws a table with a Find box and sorting. edit(row, col, value): when given, cells can be changed.
 * Returns { update(rows, cols) } to show new content without losing your place.
 */
export function tableView(box, data, { edit = null, addRow = null } = {}) {
  const st = { ...data, sort: -1, down: false, find: "", shown: PAGE };
  const count = h("span", { class: "muted", style: { fontSize: "13px", whiteSpace: "nowrap" }, role: "status" });
  const find = h("input", { placeholder: t("Find in this table"), "aria-label": t("Find in this table"), oninput: () => { st.find = find.value.trim().toLowerCase(); st.shown = PAGE; draw(); } });
  const wrap = h("div", { class: "xl-wrap" });
  const foot = h("div", { class: "row-flex wrap", style: { gap: "10px" } });
  box.replaceChildren(h("div", { class: "row-flex", style: { gap: "12px" } }, h("label", { class: "search xl-find" }, icon("search", 20), find), count), wrap, foot);

  /** The rows to show, as [row number, cells], with the title row first. */
  function order() {
    const titles = hasTitles(st.rows, st.cols);
    let list = st.rows.map((r, i) => [i, r]);
    const top = titles ? list.splice(0, 1) : [];
    if (st.find) list = list.filter(([, r]) => r.some((c) => c && c.val.toLowerCase().includes(st.find)));
    if (st.sort >= 0) {
      const k = st.sort, sign = st.down ? -1 : 1;
      const key = new Map(list.map(([i, r]) => [i, r[k] ? (r[k].n ?? numberOf(r[k].val) ?? r[k].val) : ""]));
      const words = new Intl.Collator(document.documentElement.lang, { numeric: true, sensitivity: "base" });
      list.sort(([a], [b]) => {
        const x = key.get(a), y = key.get(b);
        // Empty cells stay at the bottom either way; numbers come before words.
        if (x === "" || y === "") return (x === "") - (y === "") || a - b;
        const nx = typeof x === "number", ny = typeof y === "number";
        return (nx && ny ? x - y : nx !== ny ? (nx ? -1 : 1) : words.compare(x, y)) * sign || a - b;
      });
    }
    return { list, top };
  }
  const cellOf = (r, c) => wrap.querySelector(`td[data-r="${r}"][data-c="${c}"]`);

  function open(td) {
    if (!edit || !td || td.querySelector("input")) return;
    const r = +td.dataset.r, c = +td.dataset.c;
    const was = st.rows[r]?.[c]?.val ?? "";
    // Line ends inside a cell can't be typed in one line, so such a cell is changed in the code editor.
    if (/[\r\n]/.test(was)) return toast(t("This cell holds several lines. Change it in the code editor."));
    const inp = h("input", { value: was, class: "xl-in", "aria-label": `${colName(c)}${r + 1}`, autocomplete: "off", spellcheck: "false", enterkeyhint: "next" });
    td.style.width = td.offsetWidth + "px";
    td.classList.add("editing");
    td.replaceChildren(inp);
    inp.focus({ preventScroll: true }); inp.select();
    td.scrollIntoView({ block: "nearest", inline: "nearest" });
    let ended = false;
    const end = (keep, go) => {
      if (ended) return;
      ended = true;
      td.classList.remove("editing"); td.style.width = "";
      const v = inp.value;
      td.replaceChildren(...words(keep ? v : was));
      if (keep && v !== was) edit(r, c, v);
      if (go) queueMicrotask(() => open(go()));
    };
    const near = (dr, dc) => () => {
      const cur = cellOf(r, c);
      if (dc) return cur?.parentNode.querySelector(`td[data-c="${c + dc}"]`);
      let tr = cur?.parentNode;
      tr = dr > 0 ? tr?.nextElementSibling || (tr?.parentNode.tagName === "THEAD" ? wrap.querySelector("tbody tr") : null) : tr?.previousElementSibling;
      return tr?.querySelector(`td[data-c="${c}"]`);
    };
    inp.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") { ev.preventDefault(); end(true, near(ev.shiftKey ? -1 : 1, 0)); }
      else if (ev.key === "Tab") { ev.preventDefault(); end(true, near(0, ev.shiftKey ? -1 : 1)); }
      else if (ev.key === "Escape") { ev.stopPropagation(); end(false); }
    });
    inp.addEventListener("blur", () => end(true));
  }
  function words(v) {
    if (!st.find || !v) return [v];
    const low = v.toLowerCase();
    const i = low.indexOf(st.find);
    return i < 0 || low.length !== v.length ? [v] : [v.slice(0, i), h("mark", null, v.slice(i, i + st.find.length)), v.slice(i + st.find.length)];
  }
  const tr = ([i, cells], cls) => h("tr", { class: cls }, h("th", null, String(i + 1)), Array.from({ length: st.cols }, (_, c) => {
    const x = cells[c];
    return h("td", { class: x?.num ? "num" : null, "data-r": i, "data-c": c }, words(x?.val ?? ""));
  }));

  function draw() {
    const { list, top } = order();
    const tops = [wrap.scrollTop, wrap.scrollLeft];
    if (!st.rows.length) {
      wrap.replaceChildren(h("div", { class: "empty" }, t("This sheet is empty.")));
    } else {
      const head = h("tr", null, h("th", { class: "corner" }), Array.from({ length: st.cols }, (_, c) => {
        const on = st.sort === c;
        return h("th", { "aria-sort": on ? (st.down ? "descending" : "ascending") : null }, h("button", { class: "xl-sort" + (on ? " on" : ""), title: t("Sort by this column"), "aria-label": `${t("Sort by this column")}: ${top.length ? top[0][1][c]?.val || colName(c) : colName(c)}`,
          onclick: () => { if (!on) { st.sort = c; st.down = false; } else if (!st.down) st.down = true; else { st.sort = -1; st.down = false; } draw(); } }, colName(c), on ? icon(st.down ? "chevron-down" : "chevron-up", 13, 0) : null));
      }));
      const body = h("tbody", null, list.slice(0, st.shown).map((x) => tr(x)));
      // One listener for the whole table: a tap opens the cell.
      wrap.replaceChildren(h("table", { class: "xl" + (edit ? " can" : "") + (top.length ? " titled" : ""), onclick: (ev) => open(ev.target.closest("td")) }, h("thead", null, head, top.map((x) => tr(x, "xl-title"))), body));
      if (!list.length) wrap.append(h("div", { class: "empty" }, t("Nothing found.")));
      [wrap.scrollTop, wrap.scrollLeft] = tops;
    }
    count.textContent = st.find ? t("{n} found", { n: list.length }) : t("{n} rows", { n: st.rows.length });
    foot.replaceChildren(
      list.length > st.shown ? btn(t("Show more rows"), () => { st.shown += PAGE; draw(); }, "sm", "chevron-down") : null,
      addRow ? btn(t("Add a row"), () => addRow((r) => { st.sort = -1; st.find = find.value = ""; st.shown = Math.max(st.shown, r + 1); draw(); const td = cellOf(r, 0); td?.scrollIntoView({ block: "nearest" }); open(td); }), "sm", "plus") : null,
      st.cut ? h("span", { class: "muted", style: { fontSize: "13px" } }, t("This table is very big, so only its first part is shown.")) : null);
  }
  draw();
  return {
    /** New content after a change: redraws only what is needed so typing goes on smoothly. */
    update(next, cell) {
      const same = cell && next.cols === st.cols && next.rows.length === st.rows.length;
      Object.assign(st, next);
      if (!same) return draw();
      const td = cellOf(cell[0], cell[1]);
      const x = st.rows[cell[0]]?.[cell[1]];
      if (td && !td.querySelector("input")) { td.className = x?.num ? "num" : ""; td.replaceChildren(...words(x?.val ?? "")); }
    },
  };
}

// ---------- CSV ----------
/** The separator that splits the first lines into the same number of cells, outside quotes. */
function separatorOf(text) {
  const lines = text.slice(0, 20000).replace(/"(?:[^"]|"")*"/g, "").split(/\r?\n/).filter((l) => l.trim()).slice(0, 20);
  let best = ",", score = 0;
  for (const s of [",", ";", "\t", "|"]) {
    const counts = lines.map((l) => l.split(s).length - 1);
    const first = counts[0] || 0;
    // Lines that agree with the first one count most: "1,5;2,5" is split by ; and not by the decimal commas.
    const v = first ? counts.filter((c) => c === first).length * 100 + first : 0;
    if (v > score) { best = s; score = v; }
  }
  return best;
}

/**
 * Splits CSV text into rows of cells: quoted cells may hold the separator, line ends and "" for a quote.
 * Each cell knows where it sits in the text (a to b), so one can be changed without touching the others.
 */
export function parseCsv(text, given = "") {
  // Excel's own first line "sep=;" names the separator and isn't part of the table.
  const named = /^sep=(.)\r?\n/i.exec(text);
  const sep = given || (named ? named[1] : separatorOf(text));
  const rows = [];
  let row = [], cols = 0, cut = false, i = named ? named[0].length : 0;
  while (i < text.length) {
    const a = i;
    let val = "";
    if (text[i] === '"') {
      for (i++; i < text.length; i++) {
        if (text[i] !== '"') val += text[i];
        else if (text[i + 1] === '"') { val += '"'; i++; }
        else { i++; break; }
      }
    }
    const from = i;
    while (i < text.length && text[i] !== sep && text[i] !== "\n" && text[i] !== "\r") i++;
    val += text.slice(from, i);
    row.push({ val, num: numberOf(val) !== undefined, a, b: i });
    if (val !== "") { if (row.length <= MAX_COLS) cols = Math.max(cols, row.length); else cut = true; }
    if (text[i] === sep) {
      i++;
      if (i < text.length) continue;
      row.push({ val: "", num: false, a: i, b: i });
    }
    if (text[i] === "\r") i++;
    if (text[i] === "\n") i++;
    rows.push(row); row = [];
  }
  return { rows, cols: Math.max(cols, 1), cut, sep };
}
const quoted = (v, sep) => (v.includes(sep) || /["\r\n]/.test(v) || /^\s|\s$/.test(v) ? `"${v.replace(/"/g, '""')}"` : v);

/** The text with one cell changed. A cell past the end of a short row adds the separators it needs. */
export function withCell(text, p, r, c, v) {
  const cells = p.rows[r];
  const x = cells[c];
  if (x) return text.slice(0, x.a) + quoted(v, p.sep) + text.slice(x.b);
  const end = cells[cells.length - 1].b;
  return text.slice(0, end) + p.sep.repeat(c - cells.length + 1) + quoted(v, p.sep) + text.slice(end);
}
/** The text with an empty row added at the end. */
export function withRow(text, p) {
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  return text + (text && !text.endsWith("\n") ? eol : "") + p.sep.repeat(Math.max(p.cols - 1, 0)) + eol;
}

export function csvTable(file, box, { path, onState }) {
  let text = file.content, saved = text, modified = file.modified;
  const past = [];
  const sep = /\.tsv$/i.test(path) ? "\t" : "";
  let p = parseCsv(text, sep);
  const can = file.can_edit && (isPeek(path) ? !!file.server : canEdit(path));
  const view = tableView(box, { rows: p.rows, cols: p.cols, cut: p.cut || file.cut }, can ? { edit: change, addRow } : {});
  const state = () => onState(text !== saved);
  function put(next, cell) {
    past.push(text);
    if (past.length > 50) past.shift();
    text = next;
    // Keep the separator found first: one changed cell must not make the whole table split differently.
    p = parseCsv(text, p.sep);
    view.update({ rows: p.rows, cols: p.cols }, cell);
    state();
  }
  function change(r, c, v) { put(withCell(text, p, r, c, v), [r, c]); }
  function addRow(then) { put(withRow(text, p)); then(p.rows.length - 1); }
  async function save(force = false) {
    const sending = text;
    try {
      const r = await guarded(() => post("text", { path, content: sending, modified, force }));
      if (!r) return false;
      saved = sending; modified = r.modified;
      toast(t("Saved."));
      state();
      return true;
    } catch (e) {
      if (e.status !== 409) { fail(e); return false; }
      const a = await ask(t("This file changed somewhere else"), t("Someone or something saved it after you opened it."), [
        { label: t("Keep mine (save over it)"), value: "mine", cls: "danger" }, { label: t("Load theirs (lose my changes)"), value: "theirs" }, { label: t("Cancel"), value: null }]);
      if (a === "mine") return save(true);
      if (a === "theirs") {
        if (file.server) { saved = text; again(file.server, "view"); return false; }
        const f = await get("text", { path }).catch((x) => (fail(x), null));
        if (f) { text = saved = f.content; modified = f.modified; past.length = 0; p = parseCsv(text, sep); view.update({ rows: p.rows, cols: p.cols }); state(); }
      }
      return false;
    }
  }
  return {
    dirty: () => text !== saved,
    save: () => { document.activeElement?.classList?.contains("xl-in") && document.activeElement.blur(); return save(); },
    undo() { if (!past.length) return; text = past.pop(); p = parseCsv(text, p.sep); view.update({ rows: p.rows, cols: p.cols }); state(); },
  };
}
