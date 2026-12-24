// Guards for the screens: every word has its Arabic, and every icon used exists in the Roost pack copy.
import { test } from "node:test";
import assert from "node:assert";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

const files = (d) => readdirSync(d).flatMap((f) => (statSync(join(d, f)).isDirectory() ? files(join(d, f)) : f.endsWith(".js") ? [join(d, f)] : []));
const src = files("src").filter((f) => !f.includes("lang/") && !f.endsWith("icons.js")).map((f) => readFileSync(f, "utf8")).join("\n");
const { AR } = await import("../src/lang/ar.js");
const LANGS = { ar: AR, fr: (await import("../src/lang/fr.js")).FR, es: (await import("../src/lang/es.js")).ES, ru: (await import("../src/lang/ru.js")).RU, zh: (await import("../src/lang/zh.js")).ZH };
const { ICONS } = await import("../src/icons.js");

test("every word on screen is translated in every language", () => {
  const keys = new Set([...src.matchAll(/\bt\(\s*"((?:[^"\\]|\\.)*)"/g)].map((m) => m[1]));
  // Words kept in lists and translated later with t(label): the By type names and the page help lines.
  for (const m of src.matchAll(/\[\s*"[a-z]+",\s*"([^"]+)",\s*"[a-z-]+",\s*"[a-z]+"\s*\]/g)) keys.add(m[1]);
  for (const m of src.matchAll(/\[\s*"[a-z-]+",\s*"([A-Z][^"]{20,})"\s*\]/g)) keys.add(m[1]);
  for (const [code, words] of Object.entries(LANGS)) {
    const missing = [...keys].filter((k) => !(k in words));
    assert.deepEqual(missing, [], `add these to src/lang/${code}.js`);
  }
});

test("every language has the same words", () => {
  const en = Object.keys(AR).sort();
  for (const [code, words] of Object.entries(LANGS)) assert.deepEqual(Object.keys(words).sort(), en, `${code} differs from Arabic`);
});

test("every icon used is in the pack copy", () => {
  const used = new Set([...src.matchAll(/\b(?:icon|ibtn\([^,]+,)\s*\(?\s*"([a-z-]+)"/g)].map((m) => m[1]));
  const missing = [...used].filter((n) => !ICONS[n]);
  assert.deepEqual(missing, []);
});

test("icon buttons get their icon before what they do", () => {
  // ibtn(label, icon, action): the other way round gives a button that does nothing.
  assert.deepEqual([...src.matchAll(/ibtn\((?:t\("[^"]*"\)|[\w.]+), *(?:\(|\w+ *=>|[a-z]\w*\()[^\n]{0,40}/g)].map((m) => m[0]), []);
});

test("nothing is loaded from the internet", () => {
  assert.ok(!/https?:\/\/(?=[\w$])(?!github\.com|files\.example|192\.168\.|www\.openstreetmap\.org\/\?mlat)/.test(src.replace(/"http:\/\/www\.w3\.org\/2000\/svg"/g, "")
    // A link written as "www.…" in someone's own Markdown file: opened only when tapped.
    .replace('"https://" + u', "")), "no outside addresses in the screens");
  assert.ok(!/innerHTML|outerHTML|insertAdjacentHTML|eval\(|new Function/.test(src), "no HTML strings or eval");
});

test("placeholders match between English and every language", () => {
  for (const [code, words] of Object.entries(LANGS)) {
    for (const [en, tr] of Object.entries(words)) {
      if (en.includes("{items}")) continue;
      const a = [...en.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join();
      const b = [...tr.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join();
      assert.equal(b, a, `${code}: placeholders differ for: ${en}`);
    }
  }
});

test("words for a count of 1 match real messages", async () => {
  const { ONE } = await import("../src/lang/one.js");
  for (const [code, words] of Object.entries(ONE)) {
    for (const [en, tr] of Object.entries(words)) {
      assert.ok(en in AR, `${code}: not a real message: ${en}`);
      const a = [...en.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).filter((x) => x !== "n" && x !== "items").sort().join();
      const b = [...tr.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join();
      assert.equal(b, a, `${code}: placeholders differ for: ${en}`);
    }
  }
});

test("CSV: cells split right, and changing one leaves the rest as it was", async () => {
  // The table's own functions, without the screen parts around them.
  const code = readFileSync("src/screens/table.js", "utf8");
  const cut = (a, b) => code.slice(code.indexOf(a), code.indexOf(b));
  const m = await import("data:text/javascript," + encodeURIComponent("const MAX_COLS = 100;" + cut("export function numberOf", "/** The first row holds titles") + cut("/** The separator that splits", "export function csvTable")));
  const cells = (t) => m.parseCsv(t).rows.map((r) => r.map((c) => c.val));
  assert.deepEqual(cells('a,b\r\n"x, y","say ""hi"""\r\n'), [["a", "b"], ["x, y", 'say "hi"']]);
  assert.deepEqual(cells("n;p\nA;1,5\nB;2,5"), [["n", "p"], ["A", "1,5"], ["B", "2,5"]]);
  assert.deepEqual(cells("sep=;\r\na;b\r\n"), [["a", "b"]]);
  assert.deepEqual(cells('"line\none",2\n3,4'), [["line\none", "2"], ["3", "4"]]);
  assert.deepEqual(cells("a,,c\n,,\n1,2,"), [["a", "", "c"], ["", "", ""], ["1", "2", ""]]);
  assert.deepEqual(cells(""), []);
  const change = (t, r, c, v) => m.withCell(t, m.parseCsv(t), r, c, v);
  assert.equal(change('a, "b" ,c\r\n"q",0055,z\r\n', 1, 0, "new"), 'a, "b" ,c\r\nnew,0055,z\r\n');
  assert.equal(change("a,b,c\n1\n", 1, 2, 'x, "y"'), 'a,b,c\n1,,"x, ""y"""\n');
  assert.equal(change("sep=;\na;b\n", 0, 1, "1;2"), 'sep=;\na;"1;2"\n');
  assert.equal(m.withRow("a,b\r\n1,2", m.parseCsv("a,b\r\n1,2")), "a,b\r\n1,2\r\n,\r\n");
  for (const [s, n] of [["1,200.50", 1200.5], ["1.200,50", 1200.5], ["1,50", 1.5], ["-3", -3], ["12%", 12], ["1,234,567", 1234567], ["12:30", undefined], ["abc", undefined], ["1.2.3.4", undefined]]) assert.equal(m.numberOf(s), n, s);
});

test("links in a Markdown file stay inside its place", async () => {
  const code = readFileSync("src/screens/markdown.js", "utf8");
  const f = code.slice(code.indexOf("export function resolvePath"), code.indexOf("const slug"));
  const { resolvePath } = await import("data:text/javascript," + encodeURIComponent('const parentOf = (p) => p.slice(0, p.lastIndexOf("/"));' + f));
  assert.equal(resolvePath("media/a/b.md", "img/x%20y.png"), "media/a/img/x y.png");
  assert.equal(resolvePath("media/a/b.md", "../c.md#top"), "media/c.md");
  assert.equal(resolvePath("media/a/b.md", "/c.md"), "media/c.md");
  for (const bad of ["../../config/secrets.yaml", "https://x.y/z", "//x.y/z", "javascript:alert(1)", "data:text/html,x", "#top"]) assert.equal(resolvePath("media/a/b.md", bad), null, bad);
});
