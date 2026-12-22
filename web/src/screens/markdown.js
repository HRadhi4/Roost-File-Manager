// A Markdown file as a finished page: headings, lists, tables, ticks and pictures. The text is read by the same
// parser the code editor uses and built from plain elements, so nothing in the file can run or load from outside.
import { parser, GFM } from "@lezer/markdown";
import { t } from "../i18n.js";
import { h, icon } from "../ui.js";
import { url } from "../api.js";
import { parentOf } from "../state.js";

const md = parser.configure(GFM);
const ENT = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: "\u00a0", copy: "©", reg: "®", trade: "™", hellip: "…", mdash: "—", ndash: "–", rarr: "→", larr: "←", deg: "°", bull: "•", middot: "·", times: "×", check: "✓" };
const entity = (s) => {
  const m = /^&(?:#x([0-9a-f]+)|#(\d+)|(\w+));$/i.exec(s);
  if (!m) return s;
  const code = m[1] ? parseInt(m[1], 16) : m[2] ? +m[2] : 0;
  return code ? (code < 0x110000 ? String.fromCodePoint(code) : s) : ENT[m[3]] ?? s;
};
const unescape = (s) => s.replace(/\\([!-/:-@[-`{-~])/g, "$1").replace(/&(#x?[0-9a-f]+|\w+);/gi, entity);

/** "../img/a.png" from the file's own folder. null for anything outside this place. */
export function resolvePath(file, link) {
  let p = link.split(/[?#]/)[0];
  try { p = decodeURIComponent(p); } catch {}
  if (!p || /^[a-z][\w+.-]*:|^\/\//i.test(link)) return null;
  const root = file.split("/")[0];
  const out = p.startsWith("/") ? [root] : parentOf(file).split("/");
  for (const x of p.split("/")) {
    if (!x || x === ".") continue;
    if (x === "..") { if (out.length <= 1) return null; out.pop(); } else out.push(x);
  }
  return out.join("/");
}
const slug = (s) => s.toLowerCase().trim().replace(/[^\p{L}\p{N}\s_-]/gu, "").replace(/\s/g, "-");

/** Build the page. openPath(path) is called for links to other files here. */
export function markdownView(text, file, openPath) {
  const front = /^---\r?\n[\s\S]*?\r?\n---\r?\n/.exec(text);
  if (front) text = text.slice(front[0].length);
  const tree = md.parse(text);
  const refs = new Map();
  tree.iterate({ enter(n) {
    if (n.name !== "LinkReference") return;
    const label = n.node.getChild("LinkLabel"), u = n.node.getChild("URL");
    if (label && u) refs.set(text.slice(label.from + 1, label.to - 1).toLowerCase(), text.slice(u.from, u.to));
  } });
  const root = h("article", { class: "md", dir: "auto" });
  const headings = new Map();

  const kidsOf = (n) => { const out = []; for (let c = n.firstChild; c; c = c.nextSibling) out.push(c); return out; };
  const MARK = /Mark$|^(LinkTitle|LinkLabel|CodeInfo|TaskMarker|TableDelimiter|LinkReference)$/;

  function link(target, ...inner) {
    target = unescape(target.replace(/^<|>$/g, ""));
    if (/^(https?:|mailto:|tel:)/i.test(target)) return h("a", { href: target, target: "_blank", rel: "noopener noreferrer" }, inner);
    if (target.startsWith("#")) return h("a", { href: "#", onclick: (e) => { e.preventDefault(); let k = target.slice(1); try { k = decodeURIComponent(k); } catch {} headings.get(k.toLowerCase())?.scrollIntoView({ behavior: "smooth", block: "start" }); } }, inner);
    const p = resolvePath(file, target);
    return p ? h("a", { href: "#", onclick: (e) => { e.preventDefault(); openPath(p); } }, inner) : h("span", null, inner);
  }
  function picture(src, alt, width) {
    const p = resolvePath(file, src);
    if (!p) return /^https?:/i.test(src) ? h("a", { class: "md-out", href: src, target: "_blank", rel: "noopener noreferrer", title: t("A picture on the internet: tap to open it there") }, icon("image", 16), alt || t("Picture")) : h("span", { class: "muted" }, alt);
    const w = parseInt(width, 10);
    const img = h("img", { src: url("raw", { path: p }), alt, loading: "lazy", style: w > 0 ? { width: Math.min(w, 2000) + "px" } : null });
    img.addEventListener("error", () => img.replaceWith(h("span", { class: "md-out" }, icon("image", 16), alt || t("Picture"))));
    return img;
  }
  // A little HTML is common in README files. Pictures and line breaks are kept; every other tag just shows its text.
  function htmlBits(s) {
    const out = [];
    for (const part of s.replace(/<!--[\s\S]*?-->/g, "").replace(/<(script|style)\b[\s\S]*?<\/\1>/gi, "").split(/(<[^>]+>)/)) {
      if (!part) continue;
      if (part[0] !== "<") { out.push(unescape(part)); continue; }
      const tag = /^<\/?\s*([a-z0-9]+)/i.exec(part)?.[1]?.toLowerCase();
      const attr = (n) => new RegExp(`\\b${n}\\s*=\\s*("([^"]*)"|'([^']*)'|([^\\s>]+))`, "i").exec(part)?.slice(2).find((x) => x !== undefined) || "";
      if (tag === "img") out.push(picture(unescape(attr("src")), unescape(attr("alt")), attr("width")));
      else if (tag === "br") out.push(h("br"));
      else if (/^(p|div|tr|li|h[1-6]|summary)$/.test(tag || "") && part[1] === "/") out.push(h("br"));
    }
    return out;
  }

  function inline(n) {
    const out = [];
    let at = n.from;
    const plain = (to) => { if (to > at) out.push(text.slice(at, to).replace(/\r?\n[ \t]*/g, " ")); };
    for (const c of kidsOf(n)) {
      plain(c.from);
      at = c.to;
      out.push(...[inlineOne(c)].flat().filter((x) => x !== null && x !== ""));
      // The space right after "#" or a list mark isn't part of the words.
      if (/Mark$/.test(c.name) && !/^(Emphasis|Code|Link|Strikethrough)/.test(c.name)) while (text[at] === " ") at++;
    }
    plain(n.to);
    return out;
  }
  function inlineOne(c) {
    const s = text.slice(c.from, c.to);
    switch (c.name) {
      case "Emphasis": return h("em", null, inline(c));
      case "StrongEmphasis": return h("strong", null, inline(c));
      case "Strikethrough": return h("del", null, inline(c));
      case "InlineCode": return h("code", null, s.replace(/^`+ ?| ?`+$/g, ""));
      case "Escape": return s.slice(1);
      case "Entity": return entity(s);
      case "HardBreak": return h("br");
      case "HTMLTag": return htmlBits(s);
      case "Comment": case "ProcessingInstruction": return null;
      case "Autolink": case "URL": { const u = s.replace(/^<|>$/g, ""); return link(/^www\./i.test(u) ? "https://" + u : /^[^\s:/]+@[^\s/]+$/.test(u) ? "mailto:" + u : u, u); }
      case "Link": case "Image": {
        const marks = kidsOf(c).filter((x) => x.name === "LinkMark");
        const from = marks[0]?.to ?? c.from, to = marks[1]?.from ?? c.to;
        const label = c.getChild("LinkLabel"), u = c.getChild("URL");
        const words = text.slice(from, to);
        const key = (label ? text.slice(label.from + 1, label.to - 1) : "") || words;
        const target = u ? text.slice(u.from, u.to) : refs.get(key.toLowerCase());
        if (c.name === "Image") return target ? picture(unescape(target.replace(/^<|>$/g, "")), unescape(words)) : s;
        // "[ ]" or "[note]" with no address is just text.
        if (target === undefined) return [text.slice(c.from, from), ...inlineRange(c, from, to), text.slice(to, c.to)];
        return link(target, inlineRange(c, from, to));
      }
      default: return MARK.test(c.name) ? null : c.firstChild ? inline(c) : s;
    }
  }
  function inlineRange(n, from, to) {
    const out = [];
    let at = from;
    for (const c of kidsOf(n)) {
      if (c.from < from || c.to > to) continue;
      if (c.from > at) out.push(text.slice(at, c.from));
      out.push(inlineOne(c)); at = c.to;
    }
    if (to > at) out.push(text.slice(at, to));
    return out;
  }

  const codeText = (n) => kidsOf(n).filter((c) => c.name === "CodeText").map((c) => text.slice(c.from, c.to)).join(n.name === "CodeBlock" ? "\n" : "");
  function block(n) {
    const head = /^(?:ATX|Setext)Heading(\d)$/.exec(n.name);
    if (head) {
      const el = h("h" + head[1], null, inline(n));
      let id = slug(el.textContent), k = id, i = 1;
      while (headings.has(k)) k = `${id}-${i++}`;
      headings.set(k, el);
      return el;
    }
    switch (n.name) {
      case "Paragraph": return h("p", null, inline(n));
      case "BulletList": case "OrderedList": {
        const first = n.name === "OrderedList" ? parseInt(text.slice(n.from), 10) : 1;
        return h(n.name === "OrderedList" ? "ol" : "ul", { start: first !== 1 ? first : null }, kidsOf(n).filter((c) => c.name === "ListItem").map((li) => {
          const inner = kidsOf(li).filter((c) => c.name !== "ListMark");
          const task = inner[0]?.name === "Task";
          // A simple item shows its words directly, without the gaps of a paragraph.
          return h("li", { class: task ? "task" : null }, inner.map((c) => (c.name === "Task" ? taskOf(c) : c.name === "Paragraph" ? h("div", null, inline(c)) : block(c))));
        }));
      }
      case "Blockquote": return h("blockquote", null, kidsOf(n).map(block));
      case "FencedCode": case "CodeBlock": return h("pre", { dir: "ltr" }, h("code", null, codeText(n)));
      case "HorizontalRule": return h("hr");
      case "HTMLBlock": { const b = htmlBits(text.slice(n.from, n.to)); return b.some((x) => typeof x !== "string" || x.trim()) ? h("p", null, b) : null; }
      case "Table": {
        const line = kidsOf(n).find((c) => c.name === "TableDelimiter");
        const align = line ? text.slice(line.from, line.to).replace(/^\||\|$/g, "").split("|").map((x) => { x = x.trim(); return x.endsWith(":") ? (x.startsWith(":") ? "center" : "end") : null; }) : [];
        // Empty cells have no node of their own, so cells are counted by the bars between them.
        const row = (r, tag) => {
          const cells = []; let i = text[r.from] === "|" ? -1 : 0, bar = 0;
          for (const c of kidsOf(r)) { if (c.name === "TableDelimiter") { i++; bar++; } else if (c.name === "TableCell") cells[i] = inline(c); }
          const count = Math.max(align.length, 1);
          return h("tr", null, Array.from({ length: count }, (_, k) => h(tag, { style: align[k] ? { textAlign: align[k] } : null }, cells[k] || "")));
        };
        return h("div", { class: "md-table" }, h("table", null, h("thead", null, kidsOf(n).filter((c) => c.name === "TableHeader").map((r) => row(r, "th"))), h("tbody", null, kidsOf(n).filter((c) => c.name === "TableRow").map((r) => row(r, "td")))));
      }
      case "LinkReference": case "CommentBlock": case "ProcessingInstructionBlock": return null;
      default: return MARK.test(n.name) ? null : n.firstChild ? h("div", null, kidsOf(n).map(block)) : h("p", null, text.slice(n.from, n.to));
    }
  }
  const taskOf = (n) => {
    const m = n.getChild("TaskMarker");
    const done = m && /x/i.test(text.slice(m.from, m.to));
    return h("div", { class: done ? "done" : null }, h("span", { class: "mdbox" + (done ? " on" : ""), role: "img", "aria-label": done ? t("Done") : t("Not done") }, done ? icon("check", 14, 0) : null), h("span", null, inline(n)));
  };
  root.append(kidsOf(tree.topNode).map(block));
  if (!root.childNodes.length) root.append(h("div", { class: "empty" }, t("This file is empty.")));
  return root;
}
