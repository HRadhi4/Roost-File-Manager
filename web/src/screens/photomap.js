// The map in Photos. It is drawn here from country shapes and town names that come with the App, so nobody
// outside ever learns where your photos were taken. Shapes: Natural Earth. Towns: GeoNames (CC BY 4.0).
import { t } from "../i18n.js";
import { h, icon, ibtn, chip } from "../ui.js";
import { url } from "../api.js";

let world = null;
async function loadWorld() {
  if (world) return world;
  const at = (f) => new URL("map/" + f, new URL("./", location.href.split("#")[0]));
  const [bin, txt] = await Promise.all([fetch(at("world.bin")).then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(new Error("The map can't be opened.")))), fetch(at("towns.txt")).then((r) => (r.ok ? r.text() : ""))]);
  const b = new Uint8Array(bin);
  let i = 0;
  const num = () => { let n = 0, m = 1, x; do { x = b[i++]; n += (x & 127) * m; m *= 128; } while (x & 128); return n; };
  const signed = () => { const n = num(); return n % 2 ? -(n + 1) / 2 : n / 2; };
  const arcs = Array.from({ length: num() }, () => {
    let x = 0, y = 0;
    return Array.from({ length: num() }, () => { x += signed(); y += signed(); return [(x * 0.0036000360003600037) / 360, mercator(y * 0.001736003453784538 - 89.999)]; });
  });
  const path = new Path2D();
  for (let n = num(); n > 0; n--) {
    let first = true;
    for (let k = num(); k > 0; k--) {
      const a = signed();
      const pts = a < 0 ? arcs[-a - 1].slice().reverse() : arcs[a];
      pts.forEach(([x, y], j) => { if (first) { path.moveTo(x, y); first = false; } else if (j) path.lineTo(x, y); });
    }
    path.closePath();
  }
  const towns = txt.split("\n").filter(Boolean).map((l) => { const [name, cc, lat, lon] = l.split("\t"); return { name, cc, lat: +lat, lon: +lon, x: (+lon + 180) / 360, y: mercator(+lat) }; });
  return (world = { path, towns });
}
/** The world as a square from 0 to 1, as web maps show it. */
export function mercator(lat) {
  const s = Math.sin((Math.max(-85.05, Math.min(85.05, lat)) * Math.PI) / 180);
  return 0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI);
}
const km = (a, b) => { const r = Math.PI / 180, d = Math.sin(((b.lat - a.lat) * r) / 2) ** 2 + Math.cos(a.lat * r) * Math.cos(b.lat * r) * Math.sin(((b.lon - a.lon) * r) / 2) ** 2; return 12742 * Math.asin(Math.min(1, Math.sqrt(d))); };

/** "Manama, Bahrain": the nearest town within 60 km. */
function townOf(p, towns) {
  let best = null, dist = 60;
  for (const w of towns) {
    if (Math.abs(w.lat - p.lat) > 0.6) continue;
    const d = km(p, w);
    if (d < dist) { dist = d; best = w; }
  }
  return best;
}
const country = (cc) => { try { return new Intl.DisplayNames([document.documentElement.lang], { type: "region" }).of(cc) || cc; } catch { return cc; } };

export async function photoMap(items, without, place, photoGrid) {
  const { path, towns } = await loadWorld();
  const pts = items.map((x) => ({ item: x, lat: x.at[0], lon: x.at[1], x: (x.at[1] + 180) / 360, y: mercator(x.at[0]) }));
  // Places: photos near the same town belong together.
  const memo = new Map(), spots = new Map();
  for (const p of pts) {
    const k = `${p.lat.toFixed(2)},${p.lon.toFixed(2)}`;
    if (!memo.has(k)) memo.set(k, townOf(p, towns));
    const w = memo.get(k);
    const id = w ? `${w.name}|${w.cc}|${w.lat}` : `@${p.lat.toFixed(0)},${p.lon.toFixed(0)}`;
    if (!spots.has(id)) spots.set(id, { id, label: w ? `${w.name} (${country(w.cc)})` : `${Math.abs(p.lat).toFixed(1)}°${p.lat < 0 ? "S" : "N"} ${Math.abs(p.lon).toFixed(1)}°${p.lon < 0 ? "W" : "E"}`, pts: [] });
    spots.get(id).pts.push(p);
  }
  const list = [...spots.values()].sort((a, b) => b.pts.length - a.pts.length);

  const canvas = h("canvas", { class: "pmap", role: "img", "aria-label": t("Map of where your photos were taken"), tabindex: "0" });
  const pins = h("div", { class: "pins", dir: "ltr" });
  const names = h("div", { class: "chips pspots" });
  const under = h("div", { style: { display: "flex", flexDirection: "column", gap: "10px" } });
  const frame = h("div", { class: "pmapbox" }, canvas, pins,
    h("div", { class: "pzoom" }, ibtn(t("Zoom in"), "plus", () => zoomBy(2)), ibtn(t("Zoom out"), "minus", () => zoomBy(0.5)), ibtn(t("Show all"), "expand", () => { pick(null); fit(pts); })));
  const el = h("div", { style: { display: "flex", flexDirection: "column", gap: "12px" } }, frame, names, under);

  let W = 0, H = 0, view = place.map || null, queued = false;
  const MAXS = 6e6;
  // view: s = how many pixels the whole world is wide; x, y = the middle of the frame in world units.
  const clamp = () => { view.s = Math.max(Math.max(W, 1), Math.min(MAXS, view.s)); const hy = H / view.s / 2; view.y = hy > 0.5 ? 0.5 : Math.max(hy, Math.min(1 - hy, view.y)); view.x = ((view.x % 1) + 1) % 1; };
  function fit(some) {
    const xs = some.map((p) => p.x), ys = some.map((p) => p.y);
    const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
    const s = Math.min((W - 90) / Math.max(x1 - x0, 1e-5), (H - 90) / Math.max(y1 - y0, 1e-5), some.length === 1 || x1 - x0 < 1e-3 ? 9e4 : 4e5);
    view = { s, x: (x0 + x1) / 2, y: (y0 + y1) / 2 };
    later();
  }
  const later = () => { if (!queued) { queued = true; requestAnimationFrame(() => { queued = false; if (el.isConnected) paint(); }); } };
  const css = (v) => getComputedStyle(el).getPropertyValue(v).trim();

  function paint() {
    clamp(); place.map = view;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (canvas.width !== Math.round(W * dpr) || canvas.height !== Math.round(H * dpr)) { canvas.width = Math.round(W * dpr); canvas.height = Math.round(H * dpr); }
    const g = canvas.getContext("2d");
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.fillStyle = css("--k-image-bg"); g.fillRect(0, 0, W, H);
    const { s } = view, ox = W / 2 - view.x * s, oy = H / 2 - view.y * s;
    for (const w of [-1, 0, 1]) {
      const left = ox + w * s;
      if (left > W || left + s < 0) continue;
      g.setTransform(dpr * s, 0, 0, dpr * s, dpr * left, dpr * oy);
      g.fillStyle = css("--card"); g.fill(path, "evenodd");
      g.lineWidth = 0.8 / s; g.strokeStyle = css("--k-file"); g.globalAlpha = 0.45; g.stroke(path); g.globalAlpha = 1;
    }
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    // Town names: the biggest first, and only where there is room for the words.
    const taken = [];
    const free = (a) => !taken.some((b) => a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1]);
    const many = s < 3000 ? 60 : s < 12000 ? 600 : towns.length;
    g.font = `500 12px ${css("--font") || "sans-serif"}`; g.textAlign = "center"; g.direction = "ltr";
    const far = view.s < 20000 ? 8 : 6;
    for (let i = 0, n = 0; i < many && n < 40; i++) {
      const w = towns[i];
      let x = ox + w.x * s; const y = oy + w.y * s;
      if (x < 0) x += s; else if (x > W) x -= s;
      if (x < 20 || x > W - 20 || y < 20 || y > H - 8) continue;
      const half = g.measureText(w.name).width / 2 + far;
      const box = [x - half, y - 16, x + half, y + 6];
      if (!free(box)) continue;
      taken.push(box); n++;
      g.fillStyle = css("--muted"); g.beginPath(); g.arc(x, y, 2, 0, 7); g.fill();
      g.lineWidth = 3; g.strokeStyle = css("--card"); g.strokeText(w.name, x, y - 6);
      g.fillText(w.name, x, y - 6);
    }
    // Photos close together on the screen share one pin.
    const cell = 58, groups = new Map();
    for (const p of pts) {
      let x = ox + p.x * s; const y = oy + p.y * s;
      if (x < -40) x += s; else if (x > W + 40) x -= s;
      if (x < -40 || x > W + 40 || y < -40 || y > H + 40) continue;
      const k = `${Math.floor(x / cell)},${Math.floor(y / cell)}`;
      const c = groups.get(k) || { x: 0, y: 0, pts: [] };
      c.x += x; c.y += y; c.pts.push(p); groups.set(k, c);
    }
    const cs = [...groups.values()].map((c) => ({ x: c.x / c.pts.length, y: c.y / c.pts.length, pts: c.pts })).sort((a, b) => b.pts.length - a.pts.length);
    // Neighbouring squares can still hold pins that touch: the smaller one joins the bigger.
    const out = [];
    for (const c of cs) { const near = out.find((o) => Math.hypot(o.x - c.x, o.y - c.y) < 50); if (near) near.pts = near.pts.concat(c.pts); else out.push(c); }
    pins.replaceChildren(...out.map((c) => {
      const first = c.pts[0].item;
      return h("button", { class: "ppin", style: { left: `${c.x}px`, top: `${c.y}px` }, "aria-label": c.pts.length === 1 ? first.name : t("{n} photos", { n: c.pts.length }), onclick: () => tapped(c.pts) },
        h("img", { src: url("thumb", { path: first.path, s: 256, m: first.modified }), alt: "", draggable: "false" }), c.pts.length > 1 ? h("b", null, String(c.pts.length)) : null);
    }));
  }

  function tapped(some) {
    const w = Math.max(...some.map((p) => p.x)) - Math.min(...some.map((p) => p.x)), v = Math.max(...some.map((p) => p.y)) - Math.min(...some.map((p) => p.y));
    show(some, some.length === 1 ? null : t("{n} photos", { n: some.length }));
    // Spread out enough to come apart when nearer: go nearer too.
    if (Math.max(w, v) * view.s > 24 && view.s < 3e5) fit(some);
  }
  function show(some, title) {
    const l = some.map((p) => p.item);
    under.replaceChildren(title ? h("h2", { class: "sub" }, title) : null, photoGrid(l.slice(0, 300), l));
  }
  function pick(id) {
    place.spot = id;
    names.replaceChildren(...list.slice(0, 60).map((s) => chip(`${s.label} · ${s.pts.length}`, s.id === id, () => { if (place.spot === s.id) { pick(null); fit(pts); } else { pick(s.id); fit(s.pts); } }, null, "sm")));
    const s = list.find((x) => x.id === id);
    if (s) show(s.pts, s.label); else under.replaceChildren(without ? h("div", { class: "muted", style: { fontSize: "13px" } }, t("{n} photos don't say where they were taken.", { n: without })) : null);
  }

  function zoomBy(f, cx = W / 2, cy = H / 2) {
    const wx = view.x + (cx - W / 2) / view.s, wy = view.y + (cy - H / 2) / view.s;
    const s = Math.max(W, Math.min(MAXS, view.s * f));
    view = { s, x: wx - (cx - W / 2) / s, y: wy - (cy - H / 2) / s };
    later();
  }
  // One finger moves the map, two pinch; the wheel zooms where the mouse is.
  const down = new Map();
  let moved = false;
  frame.addEventListener("pointerdown", (e) => { if (e.target.closest(".pzoom")) return; down.set(e.pointerId, [e.clientX, e.clientY]); if (down.size === 1) moved = false; });
  frame.addEventListener("pointermove", (e) => {
    const was = down.get(e.pointerId);
    if (!was) return;
    const [dx, dy] = [e.clientX - was[0], e.clientY - was[1]];
    if (!moved && Math.hypot(dx, dy) < 5) return;
    if (!moved) { moved = true; try { frame.setPointerCapture(e.pointerId); } catch {} }
    if (down.size === 1) { view.x -= dx / view.s; view.y -= dy / view.s; later(); }
    else {
      const other = [...down.entries()].find(([k]) => k !== e.pointerId)[1];
      const r = canvas.getBoundingClientRect();
      const d0 = Math.hypot(was[0] - other[0], was[1] - other[1]), d1 = Math.hypot(e.clientX - other[0], e.clientY - other[1]);
      if (d0 > 10) zoomBy(d1 / d0, (e.clientX + other[0]) / 2 - r.left, (e.clientY + other[1]) / 2 - r.top);
    }
    down.set(e.pointerId, [e.clientX, e.clientY]);
  });
  const up = (e) => down.delete(e.pointerId);
  frame.addEventListener("pointerup", up); frame.addEventListener("pointercancel", up);
  // A drag that ends on a pin isn't a tap on it.
  frame.addEventListener("click", (e) => { if (moved) { e.stopPropagation(); e.preventDefault(); moved = false; } }, true);
  frame.addEventListener("wheel", (e) => { e.preventDefault(); const r = canvas.getBoundingClientRect(); zoomBy(Math.exp(-e.deltaY * 0.0022), e.clientX - r.left, e.clientY - r.top); }, { passive: false });
  canvas.addEventListener("dblclick", (e) => { const r = canvas.getBoundingClientRect(); zoomBy(2, e.clientX - r.left, e.clientY - r.top); });
  canvas.addEventListener("keydown", (e) => {
    const step = 60 / view.s;
    const k = { ArrowLeft: () => (view.x -= step), ArrowRight: () => (view.x += step), ArrowUp: () => (view.y -= step), ArrowDown: () => (view.y += step), "+": () => zoomBy(1.6), "=": () => zoomBy(1.6), "-": () => zoomBy(0.62) }[e.key];
    if (k) { e.preventDefault(); k(); later(); }
  });
  const size = new ResizeObserver(() => { const r = frame.getBoundingClientRect(); if (!r.width || (r.width === W && r.height === H)) return; W = r.width; H = r.height; if (view) later(); else fit(pts); });
  pick(place.spot);
  return { el, ready: () => size.observe(frame), cleanup: () => size.disconnect() };
}
