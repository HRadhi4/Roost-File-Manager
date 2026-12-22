// Guards for the screens: every word has its Arabic, and every icon used exists in the Roost pack copy.
import { test } from "node:test";
import assert from "node:assert";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

const files = (d) => readdirSync(d).flatMap((f) => (statSync(join(d, f)).isDirectory() ? files(join(d, f)) : f.endsWith(".js") ? [join(d, f)] : []));
const src = files("src").filter((f) => !f.includes("lang/") && !f.endsWith("icons.js")).map((f) => readFileSync(f, "utf8")).join("\n");
const { AR } = await import("../src/lang/ar.js");
const LANGS = { ar: AR, es: (await import("../src/lang/es.js")).ES, ru: (await import("../src/lang/ru.js")).RU, zh: (await import("../src/lang/zh.js")).ZH };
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

test("nothing is loaded from the internet", () => {
  assert.ok(!/https?:\/\/(?!github\.com|files\.example|www\.openstreetmap\.org\/\?mlat)/.test(src.replace(/"http:\/\/www\.w3\.org\/2000\/svg"/g, "")), "no outside addresses in the screens");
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
