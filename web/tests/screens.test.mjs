// Guards for the screens: every word has its Arabic, and every icon used exists in the Roost pack copy.
import { test } from "node:test";
import assert from "node:assert";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

const files = (d) => readdirSync(d).flatMap((f) => (statSync(join(d, f)).isDirectory() ? files(join(d, f)) : f.endsWith(".js") ? [join(d, f)] : []));
const src = files("src").filter((f) => !f.includes("lang/") && !f.endsWith("icons.js")).map((f) => readFileSync(f, "utf8")).join("\n");
const { AR } = await import("../src/lang/ar.js");
const { ICONS } = await import("../src/icons.js");

test("every word on screen has Arabic", () => {
  const keys = new Set([...src.matchAll(/\bt\(\s*"((?:[^"\\]|\\.)*)"/g)].map((m) => m[1]));
  const missing = [...keys].filter((k) => !(k in AR));
  assert.deepEqual(missing, [], "add these to src/lang/ar.js");
});

test("every icon used is in the pack copy", () => {
  const used = new Set([...src.matchAll(/\b(?:icon|ibtn\([^,]+,)\s*\(?\s*"([a-z-]+)"/g)].map((m) => m[1]));
  const missing = [...used].filter((n) => !ICONS[n]);
  assert.deepEqual(missing, []);
});

test("nothing is loaded from the internet", () => {
  assert.ok(!/https?:\/\/(?!github\.com|files\.example)/.test(src.replace(/"http:\/\/www\.w3\.org\/2000\/svg"/g, "")), "no outside addresses in the screens");
  assert.ok(!/innerHTML|outerHTML|insertAdjacentHTML|eval\(|new Function/.test(src), "no HTML strings or eval");
});

test("placeholders match between English and Arabic", () => {
  for (const [en, ar] of Object.entries(AR)) {
    const a = [...en.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join();
    const b = [...ar.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join();
    if (en.includes("{items}")) continue;
    assert.equal(b, a, `placeholders differ for: ${en}`);
  }
});
