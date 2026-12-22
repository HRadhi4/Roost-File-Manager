// Look at Word, Excel and PowerPoint files (read only), all inside the App: nothing is sent anywhere.
// Word pages are drawn by docx-preview; Excel and PowerPoint are read here from the file's own XML.
import { t } from "../i18n.js";
import { h } from "../ui.js";

const MAX_ROWS = 2000, MAX_COLS = 100;

const xml = (text) => new DOMParser().parseFromString(text, "application/xml");
const kids = (el, name) => [...el.getElementsByTagNameNS("*", name)];
// The relationship id ("r:id", "r:embed"), whatever prefix the file gives that namespace.
const attrR = (el, name) => [...el.attributes].find((a) => a.localName === name && a.prefix)?.value || null;

async function rels(zip, path) {
  const dir = path.slice(0, path.lastIndexOf("/") + 1);
  const relPath = `${dir}_rels/${path.slice(dir.length)}.rels`;
  const f = zip.file(relPath);
  const out = {};
  if (!f) return out;
  for (const r of kids(xml(await f.async("text")), "Relationship")) {
    const target = r.getAttribute("Target") || "";
    if (r.getAttribute("TargetMode") === "External") continue;
    out[r.getAttribute("Id")] = target.startsWith("/") ? target.slice(1) : normal(dir + target);
  }
  return out;
}
const normal = (p) => {
  const out = [];
  for (const part of p.split("/")) { if (part === "..") out.pop(); else if (part && part !== ".") out.push(part); }
  return out.join("/");
};

// ---------- Word ----------
export async function wordView(buf, box, zoomRow) {
  const { renderAsync } = await import("docx-preview");
  const styles = h("div");
  const pages = h("div", { class: "docx-box" });
  box.replaceChildren(styles, pages);
  await renderAsync(buf, pages, styles, { inWrapper: true, ignoreWidth: false, ignoreHeight: false, breakPages: true, useBase64URL: true, experimental: false, renderHeaders: true, renderFooters: true });
  safeLinks(pages);
  // Pages are paper-sized: on a phone or a narrow window they shrink to fit the width, so nothing is cut off.
  const wrap = pages.querySelector(".docx-wrapper");
  let extra = 1;
  const fit = () => {
    if (!wrap) return;
    wrap.style.zoom = "";
    const page = wrap.querySelector("section.docx");
    const need = (page?.offsetWidth || 0) + 32;
    const base = need > pages.clientWidth ? Math.max(0.3, pages.clientWidth / need) : 1;
    wrap.style.zoom = String(base * extra);
  };
  fit();
  new ResizeObserver(fit).observe(pages);
  // Bigger and Smaller, as in the PDF viewer (the page can then be scrolled sideways).
  zoomRow?.((d) => { extra = Math.min(4, Math.max(0.5, extra * (d > 0 ? 1.25 : 0.8))); fit(); });
}

/** Links in a document open in a new tab, and only ordinary web or mail links are kept. */
function safeLinks(root) {
  for (const a of root.querySelectorAll("a[href]")) {
    const href = a.getAttribute("href");
    if (/^(https?:|mailto:)/i.test(href)) { a.target = "_blank"; a.rel = "noopener noreferrer"; }
    else if (!href.startsWith("#")) a.removeAttribute("href");
  }
}

// ---------- Excel ----------
export async function sheetView(buf, box) {
  const JSZip = (await import("jszip")).default;
  const zip = await JSZip.loadAsync(buf);
  const wb = xml(await zip.file("xl/workbook.xml").async("text"));
  const wbRels = await rels(zip, "xl/workbook.xml");
  const strings = [];
  const sst = zip.file("xl/sharedStrings.xml");
  if (sst) for (const si of kids(xml(await sst.async("text")), "si")) strings.push(kids(si, "t").map((x) => x.textContent).join(""));
  const dateStyles = await readDateStyles(zip);
  const sheets = kids(wb, "sheet").filter((s) => s.getAttribute("state") !== "hidden" && s.getAttribute("state") !== "veryHidden")
    .map((s) => ({ name: s.getAttribute("name"), path: wbRels[attrR(s, "id")] })).filter((s) => s.path && zip.file(s.path));
  if (!sheets.length) throw new Error(t("This file has no sheets to show."));
  const tabs = h("div", { class: "chips sheet-tabs" });
  const area = h("div", { class: "xl-area" });
  const show = async (i) => {
    [...tabs.children].forEach((c, k) => c.classList.toggle("on", k === i));
    area.replaceChildren(h("div", { class: "empty" }, t("Opening…")));
    area.replaceChildren(await sheetTable(await zip.file(sheets[i].path).async("text"), strings, dateStyles));
  };
  sheets.forEach((s, i) => tabs.append(h("button", { class: "chip", onclick: () => show(i) }, s.name)));
  box.replaceChildren(sheets.length > 1 ? tabs : h("div"), area);
  await show(0);
}

/** A CSV or TSV file as a table. Everything shows exactly as written (0055 stays 0055). */
export function csvView(text, box, cutFile = false) {
  const { rows, cols, cut } = parseCsv(text, MAX_ROWS, MAX_COLS);
  box.replaceChildren(h("div", { class: "xl-area" }, grid(rows, cols, cut || cutFile)));
}

/** Splits CSV text into rows and cells: quoted cells may hold the separator, line ends and "" for a quote. */
export function parseCsv(text, maxRows = Infinity, maxCols = Infinity) {
  // Excel's own first line "sep=;" names the separator and isn't part of the table.
  const named = /^sep=(.)\r?\n/i.exec(text);
  if (named) text = text.slice(named[0].length);
  const sep = named ? named[1] : separatorOf(text);
  const rows = [];
  let row = [], n = 0, cols = 0, cut = false, i = 0;
  const cell = (val) => {
    if (n < maxCols) { if (val !== "") { row[n] = { val, num: /^\s*[-+]?[\d.,]*\d%?\s*$/.test(val) }; cols = Math.max(cols, n + 1); } } else cut = true;
    n++;
  };
  while (i < text.length) {
    if (rows.length >= maxRows) { cut = true; break; }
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
    cell(val + text.slice(from, i));
    if (text[i] === sep) { i++; if (i < text.length) continue; cell(""); }
    if (text[i] === "\r") i++;
    if (text[i] === "\n") i++;
    rows.push(row); row = []; n = 0;
  }
  return { rows, cols, cut };
}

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

async function readDateStyles(zip) {
  const f = zip.file("xl/styles.xml");
  const out = new Set();
  if (!f) return out;
  const doc = xml(await f.async("text"));
  const custom = {};
  for (const n of kids(doc, "numFmt")) custom[n.getAttribute("numFmtId")] = n.getAttribute("formatCode") || "";
  const xfs = kids(doc, "cellXfs")[0];
  if (!xfs) return out;
  kids(xfs, "xf").forEach((xf, i) => {
    const id = +xf.getAttribute("numFmtId");
    const code = custom[id] || "";
    // Excel's own date formats, or a custom one made of day/month/year letters.
    if ((id >= 14 && id <= 22) || (id >= 45 && id <= 47) || (/[dmy]/i.test(code.replace(/"[^"]*"|\[[^\]]*\]/g, "")) && !/0/.test(code))) out.add(i);
  });
  return out;
}

const colName = (n) => { let s = ""; n++; while (n > 0) { const m = (n - 1) % 26; s = String.fromCharCode(65 + m) + s; n = Math.floor((n - 1) / 26); } return s; };
const colIndex = (ref) => { let n = 0; for (const ch of ref.replace(/\d+/g, "")) n = n * 26 + ch.charCodeAt(0) - 64; return n - 1; };

async function sheetTable(text, strings, dateStyles) {
  const doc = xml(text);
  const rows = [];
  let maxCol = 0, cut = false;
  for (const row of kids(doc, "row")) {
    const r = +row.getAttribute("r") - 1;
    if (r >= MAX_ROWS) { cut = true; break; }
    for (const c of kids(row, "c")) {
      const ci = colIndex(c.getAttribute("r") || "A1");
      if (ci >= MAX_COLS) { cut = true; continue; }
      const type = c.getAttribute("t");
      const v = kids(c, "v")[0]?.textContent ?? "";
      let val;
      if (type === "s") val = strings[+v] ?? "";
      else if (type === "inlineStr") val = kids(c, "t").map((x) => x.textContent).join("");
      else if (type === "b") val = v === "1" ? "TRUE" : "FALSE";
      else if (type === "str" || type === "e") val = v;
      else if (v !== "" && dateStyles.has(+c.getAttribute("s"))) val = excelDate(+v);
      else val = v !== "" && !isNaN(+v) ? (+v).toLocaleString(document.documentElement.lang, { maximumFractionDigits: 10 }) : v;
      // A formula Excel never worked out (e.g. made by a program) shows as the formula itself.
      if (val === "" && kids(c, "f")[0]?.textContent) val = "=" + kids(c, "f")[0].textContent;
      if (val === "") continue;
      (rows[r] ||= [])[ci] = { val, num: !type && v !== "" && !isNaN(+v) };
      maxCol = Math.max(maxCol, ci + 1);
    }
  }
  return grid(rows, maxCol, cut);
}

/** The table itself: letters on top, numbers at the side, like Excel. */
function grid(rows, maxCol, cut) {
  const last = rows.length;
  if (!last) return h("div", { class: "empty" }, t("This sheet is empty."));
  const head = h("tr", null, h("th", { class: "corner" }), ...Array.from({ length: maxCol }, (_, i) => h("th", null, colName(i))));
  const body = [];
  for (let r = 0; r < last; r++) {
    const cells = rows[r] || [];
    body.push(h("tr", null, h("th", null, String(r + 1)), ...Array.from({ length: maxCol }, (_, i) => h("td", { class: cells[i]?.num ? "num" : "" }, cells[i]?.val ?? ""))));
  }
  return h("div", { class: "xl-wrap" }, h("table", { class: "xl" }, h("thead", null, head), h("tbody", null, body)),
    cut ? h("div", { class: "muted", style: { padding: "10px", fontSize: "13px" } }, t("Showing the first {rows} rows and {cols} columns. Download the file to see everything.", { rows: MAX_ROWS, cols: MAX_COLS })) : null);
}

function excelDate(serial) {
  // Day 1 is 1 January 1900 (with Excel's leap-year quirk); the part after the dot is the time.
  const ms = Math.round((serial - 25569) * 86400000);
  const d = new Date(ms);
  if (isNaN(d)) return String(serial);
  const timeOnly = serial < 1, dateOnly = serial % 1 === 0;
  return d.toLocaleString(document.documentElement.lang, { timeZone: "UTC", ...(timeOnly ? { timeStyle: "short" } : dateOnly ? { dateStyle: "medium" } : { dateStyle: "medium", timeStyle: "short" }) });
}

// ---------- PowerPoint ----------
export async function slidesView(buf, box) {
  const JSZip = (await import("jszip")).default;
  const zip = await JSZip.loadAsync(buf);
  const pres = xml(await zip.file("ppt/presentation.xml").async("text"));
  const pRels = await rels(zip, "ppt/presentation.xml");
  const size = kids(pres, "sldSz")[0];
  const ratio = size ? +size.getAttribute("cx") / +size.getAttribute("cy") : 16 / 9;
  const order = kids(pres, "sldId").map((s) => pRels[attrR(s, "id")]).filter((p) => p && zip.file(p));
  if (!order.length) throw new Error(t("This file has no slides to show."));
  const urls = [];
  const list = h("div", { class: "slides" });
  box.replaceChildren(list);
  for (const [i, path] of order.entries()) {
    const doc = xml(await zip.file(path).async("text"));
    const sRels = await rels(zip, path);
    const parts = [];
    for (const sp of kids(doc, "sp")) {
      const ph = kids(sp, "ph")[0]?.getAttribute("type") || "";
      const paras = kids(sp, "p").map((p) => kids(p, "t").map((x) => x.textContent).join("")).filter((x) => x.trim());
      if (!paras.length) continue;
      const title = ph === "title" || ph === "ctrTitle";
      parts.push(title ? h("div", { class: "s-title" }, paras.join(" ")) : h("div", { class: "s-text" }, paras.map((p) => h("p", null, p))));
    }
    const pics = [];
    for (const pic of kids(doc, "blip")) {
      const target = sRels[attrR(pic, "embed")];
      const f = target && zip.file(target);
      if (!f || !/\.(png|jpe?g|gif|webp|bmp)$/i.test(target)) continue;
      const u = URL.createObjectURL(await f.async("blob"));
      urls.push(u);
      pics.push(h("img", { src: u, alt: "", loading: "lazy" }));
    }
    list.append(h("section", { class: "slide", style: { aspectRatio: String(ratio) } },
      h("span", { class: "s-num" }, t("Slide {n}", { n: i + 1 })), ...parts, pics.length ? h("div", { class: "s-pics" }, pics) : null));
  }
  return () => urls.forEach((u) => URL.revokeObjectURL(u));
}
