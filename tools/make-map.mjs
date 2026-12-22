// Makes the offline map used by Photos (web/src/map): country shapes from Natural Earth (public domain,
// through the world-atlas package) and town names from GeoNames (CC BY 4.0, through all-the-cities).
// Run it in a folder with both packages installed: node make-map.mjs <output folder>
import { createRequire } from "node:module";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
const require = createRequire(join(process.cwd(), "x.js"));
const out = process.argv[2];

const w = require("world-atlas/countries-50m.json");
const bytes = [];
const num = (n) => { while (n > 127) { bytes.push((n & 127) | 128); n = Math.floor(n / 128); } bytes.push(n); };
const signed = (n) => num(n < 0 ? -n * 2 - 1 : n * 2);
num(w.arcs.length);
for (const a of w.arcs) { num(a.length); for (const [x, y] of a) { signed(x); signed(y); } }
const rings = w.objects.countries.geometries.flatMap((g) => (g.type === "Polygon" ? g.arcs : g.type === "MultiPolygon" ? g.arcs.flat() : []));
num(rings.length);
for (const r of rings) { num(r.length); r.forEach(signed); }
writeFileSync(join(out, "world.bin"), Buffer.from(bytes));

// Towns over 50,000 people; in small countries, places over 5,000 too.
const all = require("all-the-cities");
const big = new Map();
for (const c of all) if (c.population >= 50000) big.set(c.country, (big.get(c.country) || 0) + 1);
const keep = all.filter((c) => c.population >= 50000 || c.featureCode === "PPLC" || (c.population >= 5000 && (big.get(c.country) || 0) < 12 && c.featureCode !== "PPLX"));
keep.sort((a, b) => b.population - a.population);
writeFileSync(join(out, "towns.txt"), keep.map((c) => `${c.name}\t${c.country}\t${c.loc.coordinates[1].toFixed(2)}\t${c.loc.coordinates[0].toFixed(2)}`).join("\n"));
console.log(rings.length, "shapes,", keep.length, "towns; transform", w.transform);
