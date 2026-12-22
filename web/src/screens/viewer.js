// Viewers: picture (crop and resize only), SVG, sound, video, PDF, drawings (DXF and DWG) and archives.
import { get, post, url } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, ibtn, chip, btn, tile, bytes, sheet, sheetTitle, toast, ask } from "../ui.js";
import { S, nameOf, parentOf, canEdit, canUpload, changed, sortEntries } from "../state.js";
import { addFiles } from "../upload.js";
import { go, isTablet, backBtn, goBack, showing } from "../main.js";
import { castBtn } from "../cast.js";
import { guarded, fail, download, prettyPath, shareLink, photoRows, viewerOf, openEntry } from "../actions.js";
import { logViewer } from "./logview.js";
import { archiveScreen } from "./archive.js";
import { pageMenu } from "../help.js";

const header = (title, sub, right, page = "viewer", items = []) =>
  h("div", { class: "pad" }, h("div", { class: "row-flex head" },
    backBtn(),
    h("div", { class: "grow ttl" }, h("h1", { class: "title small nm", title, "data-name": title }, title), sub ? h("span", { class: "muted" }, sub) : null),
    right, pageMenu(page, items)));

export function viewerScreen(path) {
  const root = h("div", { class: "screen" }, h("div", { class: "empty" }, t("Opening…")));
  let cleanup = () => {};
  guarded(() => get("entry", { path }))
    .then((e) => {
      const s = { ...e, path };
      const view = { image: imageViewer, svg: svgViewer, sound: soundViewer, video: videoViewer, pdf: pdfViewer, office: officeViewer, drawing: drawingViewer, zip: (x) => ({ el: archiveScreen(x) }), md: mdViewer, log: logViewer }[viewerOf(e)];
      if (!view) return go(`files/${parentOf(path)}`);
      const v = view(s);
      cleanup = v.cleanup || cleanup;
      root.replaceWith(v.el);
    })
    .catch((e) => root.replaceChildren(h("div", { class: "empty", style: { height: "100%", justifyContent: "center" } }, icon("warning", 48, 0.3), t(e.message), btn(t("Back"), goBack, "primary"))));
  return { el: root, cleanup: () => cleanup() };
}

// ---------- the small window: photos, videos and music over the page they were opened from ----------
/** Fills the window. Returns what to do when it closes. */
export function popView(path, box) {
  let done = () => {}, gone = false;
  guarded(() => get("entry", { path })).then((e) => {
    if (gone) return;
    if (!e) return goBack();
    const x = { ...e, path };
    const view = { image: imageViewer, sound: soundViewer, video: videoViewer }[viewerOf(x)];
    // Any other file has its own page.
    if (!view) return go(`view/${path}`, { replace: true });
    const v = view(x, true);
    done = v.cleanup;
    box.classList.add("p-" + x.kind);
    box.replaceChildren(v.el);
    v.el.querySelector(".pop-big")?.focus({ preventScroll: true });
  }).catch((er) => box.replaceChildren(h("div", { class: "empty" }, icon("warning", 48, 0.3), t(er.message), btn(t("Close"), goBack, "primary"))));
  return () => { gone = true; done(); };
}
/** The line on top of the window: the name, then play on a TV, full screen and close. */
const popHead = (title, sub, cast, now) => h("div", { class: "row-flex head pop-head" },
  h("div", { class: "grow ttl" }, h("h2", { class: "nm cut", title, "data-name": title }, title), h("span", { class: "muted sub-line" }, sub)),
  cast,
  // The page carries on where the window was.
  ibtn(t("Full screen"), "expand", () => { const n = now(); S.resume = n; go(`view/${n.path}`, { replace: true }); }, { class: "bare pop-big" }),
  ibtn(t("Close"), "close", goBack, { class: "bare" }));
const resumeAt = (path) => { const r = S.resume; S.resume = null; return r?.path === path ? r : null; };

// ---------- picture: crop and resize ----------
const RATIOS = [["Free crop", 0], ["Square", 1], ["4:3", 4 / 3], ["16:9", 16 / 9], ["9:16", 9 / 16]];

function imageViewer(e, pop = false) {
  const root = h("div", { class: pop ? "pop-in" : "screen" });
  const st = { mode: "view", ratio: 0, ratioName: "Free crop", w: 0, h: 0, nw: 0, nh: 0, lock: true, crop: null, info: null };
  const img = h("img", { src: url("raw", { path: e.path }), alt: e.name, draggable: "false" });
  // On a wide screen the picture takes the whole height, with the buttons in a column beside it.
  const wide = isTablet() && window.innerWidth >= 1100;
  const stage = h("div", { class: "viewer-stage", style: pop ? null : { height: wide ? "calc(100vh - 140px)" : isTablet() ? "min(60vh, 560px)" : "min(55vh, 420px)", flex: wide ? "1 1 auto" : null, minWidth: 0 } }, img);
  const box = h("div", { class: "cropbox", style: { display: "none" } });
  ["33.3%", "66.6%"].forEach((p) => { box.append(h("div", { class: "g", style: { left: p, top: 0, bottom: 0, width: "1px" } }), h("div", { class: "g", style: { top: p, left: 0, right: 0, height: "1px" } })); });
  const corners = [["left", "top"], ["right", "top"], ["left", "bottom"], ["right", "bottom"]].map(([a, b]) => {
    const c = h("div", { class: "h", "data-c": a[0] + b[0], style: { [a]: "-5px", [b]: "-5px", [`border${a === "left" ? "Right" : "Left"}`]: "none", [`border${b === "top" ? "Bottom" : "Top"}`]: "none", cursor: a === b ? "nwse-resize" : "nesw-resize" } });
    box.append(c);
    return c;
  });
  stage.append(box);
  const panel = h("div", { style: { display: "flex", flexDirection: "column", gap: "14px" } });
  // On a phone the name needs the room at the top, so this button sits with the others under the picture.
  const cast = castBtn(() => e);
  const canSave = canUpload(e.path);

  const imgRect = () => {
    const r = img.getBoundingClientRect(), s = stage.getBoundingClientRect();
    return { x: r.left - s.left, y: r.top - s.top, w: r.width, h: r.height };
  };
  const placeBox = () => {
    if (!st.crop) return (box.style.display = "none");
    const r = imgRect();
    Object.assign(box.style, { display: "block", left: r.x + st.crop.x * r.w + "px", top: r.y + st.crop.y * r.h + "px", width: st.crop.w * r.w + "px", height: st.crop.h * r.h + "px" });
  };
  const setRatio = (name, ratio) => {
    st.ratio = ratio;
    st.ratioName = name;
    // Largest centred frame of that shape (crop is kept in fractions of the picture).
    const ar = st.info.width / st.info.height;
    let w = 1, hh = 1;
    if (ratio) { if (ratio > ar) hh = ar / ratio; else w = ratio / ar; }
    w *= 0.9; hh *= 0.9;
    st.crop = { x: (1 - w) / 2, y: (1 - hh) / 2, w, h: hh };
    placeBox();
    updateSize();
  };
  // Dragging the frame or its corners.
  let drag = null;
  box.addEventListener("pointerdown", (ev) => {
    ev.preventDefault();
    box.setPointerCapture(ev.pointerId);
    drag = { c: ev.target.dataset.c || "move", x: ev.clientX, y: ev.clientY, start: { ...st.crop } };
  });
  box.addEventListener("pointermove", (ev) => {
    if (!drag) return;
    const r = imgRect();
    const dx = (ev.clientX - drag.x) / r.w, dy = (ev.clientY - drag.y) / r.h;
    let { x, y, w, h: hh } = drag.start;
    const min = 0.05;
    if (drag.c === "move") { x = Math.min(Math.max(0, x + dx), 1 - w); y = Math.min(Math.max(0, y + dy), 1 - hh); }
    else {
      if (drag.c.includes("l")) { const nx = Math.min(Math.max(0, x + dx), x + w - min); w += x - nx; x = nx; }
      if (drag.c.includes("r")) w = Math.min(Math.max(min, w + dx), 1 - x);
      if (drag.c.includes("t")) { const ny = Math.min(Math.max(0, y + dy), y + hh - min); hh += y - ny; y = ny; }
      if (drag.c.includes("b")) hh = Math.min(Math.max(min, hh + dy), 1 - y);
      if (st.ratio) {
        const ar = st.info.width / st.info.height;
        hh = Math.min((w * ar) / st.ratio, 1 - y);
        w = (hh * st.ratio) / ar;
      }
    }
    st.crop = { x, y, w, h: hh };
    placeBox();
    updateSize();
  });
  box.addEventListener("pointerup", () => (drag = null));
  window.addEventListener("resize", placeBox);

  const wIn = h("input", { type: "number", min: 1, max: 20000, "aria-label": t("Width in pixels") });
  const hIn = h("input", { type: "number", min: 1, max: 20000, "aria-label": t("Height in pixels") });
  const est = h("div", { class: "muted", style: { fontSize: "13px" } });
  const cropPx = () => st.crop ? { x: Math.round(st.crop.x * st.info.width), y: Math.round(st.crop.y * st.info.height), w: Math.round(st.crop.w * st.info.width), h: Math.round(st.crop.h * st.info.height) } : null;
  function updateSize(keep) {
    const c = cropPx();
    const bw = c ? c.w : st.info.width, bh = c ? c.h : st.info.height;
    if (!keep) { st.nw = bw; st.nh = bh; }
    wIn.value = st.nw;
    hIn.value = st.nh;
    const ratio = (st.nw * st.nh) / (st.info.width * st.info.height);
    est.textContent = t("About {size} after saving", { size: bytes(Math.max(10000, e.size * ratio)) });
  }
  wIn.oninput = () => { st.nw = +wIn.value || 1; if (st.lock) { const c = cropPx(); st.nh = Math.round((st.nw * (c ? c.h : st.info.height)) / (c ? c.w : st.info.width)); } updateSize(true); };
  hIn.oninput = () => { st.nh = +hIn.value || 1; if (st.lock) { const c = cropPx(); st.nw = Math.round((st.nh * (c ? c.w : st.info.width)) / (c ? c.h : st.info.height)); } updateSize(true); };
  const preset = (f) => { const c = cropPx(); const bw = c ? c.w : st.info.width, bh = c ? c.h : st.info.height; const s = f(bw, bh); st.nw = Math.max(1, Math.round(bw * s)); st.nh = Math.max(1, Math.round(bh * s)); updateSize(true); };

  async function saveAs(mode) {
    if (mode === "replace" && !(await ask(t("Replace the original?"), t("The original goes to the recycle bin, so you can still get it back."), [{ label: t("Replace original"), value: true, cls: "primary" }, { label: t("Cancel"), value: false }]))) return;
    try {
      const r = await post("image/edit", { path: e.path, crop: st.mode === "crop" ? cropPx() : null, width: st.nw, height: st.nh, save: mode });
      toast(mode === "replace" ? t("Saved.") : t("Saved as {name}.", { name: nameOf(r.path) }));
      changed();
      go(`view/${r.path}`);
    } catch (er) { fail(er); }
  }

  function drawPanel() {
    st.mode === "crop" ? (st.crop || setRatio(st.ratioName, st.ratio)) : ((st.crop = null), placeBox());
    if (st.mode !== "crop") updateSize(st.mode === "resize");
    panel.replaceChildren(
      canSave ? h("div", { class: "seg" }, chip(t("Crop"), st.mode === "crop", () => { st.mode = st.mode === "crop" ? "view" : "crop"; drawPanel(); }, "crop"),
        chip(t("Resize"), st.mode === "resize", () => { st.mode = st.mode === "resize" ? "view" : "resize"; if (st.mode === "resize") updateSize(); drawPanel(); }, "expand")) : null,
      st.mode === "crop" ? h("div", { style: { display: "flex", flexDirection: "column", gap: "8px" } }, h("div", { style: { fontSize: "14px", fontWeight: 600 } }, t("Crop shape")),
        h("div", { class: "row-flex", style: { gap: "8px" } }, RATIOS.map(([n, r]) => chip(t(n), st.ratioName === n, () => { setRatio(n, r); drawPanel(); }, null, "grow")))) : null,
      st.mode !== "view" ? h("div", { style: { display: "flex", flexDirection: "column", gap: "8px" } }, h("div", { style: { fontSize: "14px", fontWeight: 600 } }, t("New size")),
        h("div", { class: "row-flex", style: { alignItems: "flex-end", gap: "8px" } }, h("label", { class: "field flex" }, t("Width"), wIn),
          h("button", { class: "ibtn " + (st.lock ? "on" : ""), "aria-pressed": st.lock ? "true" : "false", "aria-label": t("Keep the shape when changing size"), title: t("Keep the shape"), onclick: () => { st.lock = !st.lock; drawPanel(); } }, icon(st.lock ? "link" : "link-off", 20)),
          h("label", { class: "field flex" }, t("Height"), hIn)),
        h("div", { class: "row-flex", style: { gap: "8px" } }, chip(t("Half size"), false, () => preset(() => 0.5), null, "grow sm"), chip("Full HD", false, () => preset((w, hh) => Math.min(1, 1920 / Math.max(w, hh))), null, "grow sm"),
          chip(t("Small for web"), false, () => preset((w, hh) => Math.min(1, 1200 / Math.max(w, hh))), null, "grow sm")), est) : null,
      st.mode !== "view" ? h("div", { class: "row-flex", style: { marginTop: "6px" } }, canEdit(e.path) ? btn(t("Replace original"), () => saveAs("replace"), "big flex") : null, btn(t("Save as copy"), () => saveAs("copy"), "primary big flex"))
        : h("div", { class: "row-flex wrap vbtns" }, btn(t("Download"), () => download(e.path), "big flex", "download"),
          list.length > 1 ? btn(t("Slideshow"), () => startShow(), "big flex", "play") : null,
          canEdit(e.path) && S.me.share_links ? btn(t("Share"), () => shareLink(e.path), "big flex", "share") : null,
          pop || isTablet() ? null : cast),
      st.mode === "view" && st.info?.photo ? h("div", { class: "card", style: { gap: "8px", fontSize: "14px" } }, photoRows(st.info.photo)) : null);
  }

  const loadInfo = () => {
    const want = e.path;
    get("image/info", { path: want }).then((info) => {
      if (want !== e.path) return;
      st.info = info;
      root.querySelector(".sub-line").textContent = `${info.width} × ${info.height} · ${bytes(info.size)}`;
      drawPanel();
    }).catch(fail);
  };
  loadInfo();
  img.onload = () => {
    placeBox();
    // The small window takes the first picture's shape (within reason) and keeps it, so it doesn't jump from one to the next.
    if (pop && !stage.style.aspectRatio) stage.style.aspectRatio = Math.min(1.8, Math.max(0.8, img.naturalWidth / img.naturalHeight || 1.5));
  };

  // ---- Going through the folder's pictures: swipe, arrow keys or the side buttons, like any gallery. ----
  let list = [e], idx = 0, showT = 0;
  const rtl = () => document.documentElement.dir === "rtl";
  const touch = matchMedia("(pointer: coarse)").matches;
  const count = h("div", { class: "vcount", hidden: true });
  const side = (d) => h("button", { class: `vside ${d > 0 ? "next" : "prev"}`, "aria-label": d > 0 ? t("Next picture") : t("Previous picture"), onclick: (ev) => { ev.stopPropagation(); stopShow(); step(d); } },
    icon((d > 0) !== rtl() ? "chevron-right" : "chevron-left", 26, 0));
  const prevB = side(-1), nextB = side(1);
  const showBtn = h("button", { class: "vshow", hidden: true, "aria-label": t("Stop the slideshow"), onclick: (ev) => { ev.stopPropagation(); stopShow(); } }, icon("pause", 24, 0));
  stage.append(count, showBtn, ...(touch ? [] : [prevB, nextB]));
  const marks = () => {
    count.hidden = list.length < 2;
    count.textContent = t("{n} of {total}", { n: idx + 1, total: list.length });
    prevB.hidden = idx === 0;
    nextB.hidden = idx >= list.length - 1;
  };
  marks();
  folderOf(e, "image").then((l) => { list = l; idx = Math.max(0, list.findIndex((x) => x.path === e.path)); marks(); if (st.info) drawPanel(); preload(); if (S.autoShow) { S.autoShow = false; if (list.length > 1) startShow(); } });
  const preload = () => [idx - 1, idx + 1].forEach((n) => { if (list[n]) new Image().src = url("raw", { path: list[n].path }); });

  // Zoom: pinch with two fingers or double-tap; drag to look around a zoomed picture.
  let zoom = { s: 1, x: 0, y: 0 };
  const apply = (anim, slide = 0) => {
    img.style.transition = anim ? "transform .22s ease, opacity .22s ease" : "none";
    img.style.transform = `translate(${zoom.x + slide}px, ${zoom.y}px) scale(${zoom.s})`;
  };
  const clampPan = () => {
    const r = stage.getBoundingClientRect(), w = img.offsetWidth * zoom.s, hh = img.offsetHeight * zoom.s;
    const mx = Math.max(0, (w - r.width) / 2), my = Math.max(0, (hh - r.height) / 2);
    zoom.x = Math.min(mx, Math.max(-mx, zoom.x));
    zoom.y = Math.min(my, Math.max(-my, zoom.y));
  };
  const resetZoom = (anim = true) => { zoom = { s: 1, x: 0, y: 0 }; apply(anim); };

  function show(n, from = 0) {
    e = list[n];
    idx = n;
    st.info = null;
    st.crop = null;
    resetZoom(false);
    img.style.opacity = "0";
    img.src = url("raw", { path: e.path });
    img.alt = e.name;
    img.onload = () => {
      placeBox();
      // The new picture comes in from the side it was swiped from.
      zoom.x = from * 60; apply(false); img.style.opacity = "0";
      requestAnimationFrame(() => { zoom.x = 0; apply(true); img.style.opacity = "1"; });
    };
    const ttl = root.querySelector(".head .nm");
    ttl.textContent = e.name; ttl.title = e.name; ttl.dataset.name = e.name;
    root.querySelector(".sub-line").textContent = bytes(e.size);
    showing(e.path);
    marks();
    loadInfo();
    preload();
  }
  function step(d) {
    if (st.mode !== "view") return;
    const n = idx + d;
    if (n < 0 || n >= list.length) { zoom.x = -d * 24; apply(true); setTimeout(() => { zoom.x = 0; apply(true); }, 180); return false; }
    // Out to one side, in from the other.
    zoom.x = -d * 80 * (rtl() ? -1 : 1); apply(true); img.style.opacity = "0";
    setTimeout(() => show(n, d * (rtl() ? -1 : 1)), 160);
    return true;
  }
  function startShow() {
    stopShow();
    showBtn.hidden = false;
    stage.classList.add("showing");
    showT = setInterval(() => { if (!step(1)) show(0, 1); }, 4000);
  }
  function stopShow() { clearInterval(showT); showT = 0; showBtn.hidden = true; stage.classList.remove("showing"); }

  const pts = new Map();
  let g = null, lastTap = 0;
  const dist = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);
  stage.addEventListener("pointerdown", (ev) => {
    if (st.mode !== "view" || ev.target.closest("button")) return;
    stage.setPointerCapture(ev.pointerId);
    pts.set(ev.pointerId, { x: ev.clientX, y: ev.clientY });
    if (showT) stopShow();
    if (pts.size === 2) { const [p, q] = [...pts.values()]; g = { pinch: true, d: dist(p, q), s: zoom.s }; }
    else g = { pinch: false, sx: ev.clientX, sy: ev.clientY, x: zoom.x, y: zoom.y };
  });
  stage.addEventListener("pointermove", (ev) => {
    if (!g || !pts.has(ev.pointerId)) return;
    pts.set(ev.pointerId, { x: ev.clientX, y: ev.clientY });
    if (g.pinch) {
      if (pts.size < 2) return;
      const [p, q] = [...pts.values()];
      zoom.s = Math.min(5, Math.max(1, (g.s * dist(p, q)) / g.d));
      clampPan(); apply(false);
    } else if (zoom.s > 1) {
      zoom.x = g.x + ev.clientX - g.sx; zoom.y = g.y + ev.clientY - g.sy;
      clampPan(); apply(false);
    } else if (list.length > 1) {
      // The picture follows the finger while swiping.
      apply(false, ev.clientX - g.sx);
    }
  });
  const lift = (ev) => {
    if (!pts.has(ev.pointerId)) return;
    pts.delete(ev.pointerId);
    if (!g) return;
    if (g.pinch) { if (pts.size === 0) { if (zoom.s < 1.05) resetZoom(); g = null; } return; }
    const dx = ev.clientX - g.sx, dy = ev.clientY - g.sy;
    g = null;
    if (Math.abs(dx) < 8 && Math.abs(dy) < 8) {
      // Double-tap: zoom in where you tapped, or back out.
      if (Date.now() - lastTap < 320) {
        lastTap = 0;
        if (zoom.s > 1) resetZoom();
        else {
          const r = img.getBoundingClientRect();
          zoom.s = 2.5;
          zoom.x = (r.left + r.width / 2 - ev.clientX) * 1.5; zoom.y = (r.top + r.height / 2 - ev.clientY) * 1.5;
          clampPan(); apply(true);
        }
      } else lastTap = Date.now();
      return;
    }
    if (zoom.s > 1) return;
    if (Math.abs(dx) > 50 && Math.abs(dx) > Math.abs(dy)) step((dx < 0) !== rtl() ? 1 : -1);
    else apply(true);
  };
  stage.addEventListener("pointerup", lift);
  stage.addEventListener("pointercancel", lift);
  // Ctrl + mouse wheel zooms on a computer, like in other picture viewers.
  stage.addEventListener("wheel", (ev) => {
    if (st.mode !== "view" || !(ev.ctrlKey || zoom.s > 1)) return;
    ev.preventDefault();
    zoom.s = Math.min(5, Math.max(1, zoom.s * (ev.deltaY < 0 ? 1.15 : 1 / 1.15)));
    if (zoom.s === 1) zoom = { s: 1, x: 0, y: 0 };
    clampPan(); apply(true);
  }, { passive: false });
  const onKey = (ev) => {
    if (st.mode !== "view" || document.querySelector(".sheet-wrap") || ev.target.closest?.("input, textarea")) return;
    const fwd = rtl() ? "ArrowLeft" : "ArrowRight", back = rtl() ? "ArrowRight" : "ArrowLeft";
    if (ev.key === fwd) { stopShow(); step(1); }
    else if (ev.key === back) { stopShow(); step(-1); }
    else if (ev.key === " " && list.length > 1) { ev.preventDefault(); showT ? stopShow() : startShow(); }
    else if (ev.key === "+" || ev.key === "=") { zoom.s = Math.min(5, zoom.s * 1.25); clampPan(); apply(true); }
    else if (ev.key === "-") { zoom.s = Math.max(1, zoom.s / 1.25); if (zoom.s === 1) zoom = { s: 1, x: 0, y: 0 }; clampPan(); apply(true); }
    else if (ev.key === "0") resetZoom();
  };
  window.addEventListener("keydown", onKey);
  const undo = () => { window.removeEventListener("resize", placeBox); window.removeEventListener("keydown", onKey); stopShow(); };
  if (pop) {
    root.append(popHead(e.name, bytes(e.size), cast, () => ({ path: e.path })), stage);
    return { el: root, cleanup: undo };
  }
  const head = header(e.name, "", isTablet() ? cast : null, "viewer", e.path.startsWith("peek/") ? [] : [{ label: t("Add to album"), icon: "image-add", run: () => import("../albums.js").then((m) => m.albumSheet([e.path])) }]);
  head.querySelector(".muted")?.remove();
  head.querySelector(".grow").append(h("span", { class: "muted sub-line", style: { fontSize: "13px" } }, bytes(e.size)));
  root.append(head, wide
    ? h("div", { class: "scroll", style: { padding: "6px 28px 24px", display: "flex", gap: "20px", alignItems: "flex-start", width: "100%" } },
        stage, h("div", { style: { width: "340px", flex: "none", display: "flex", flexDirection: "column", gap: "14px" } }, panel))
    : h("div", { class: "scroll", style: { padding: "14px 20px 30px", display: "flex", flexDirection: "column", gap: "14px", maxWidth: "760px", width: "100%", marginInline: "auto" } }, stage, panel));
  return { el: root, cleanup: undo };
}

// ---------- SVG ----------
function svgViewer(e) {
  const st = { zoom: "fit", dark: false, code: null };
  const root = h("div", { class: "screen" });
  const area = h("div", { class: "checker", style: { height: isTablet() ? "60vh" : "260px", borderRadius: "14px", display: "flex", alignItems: "center", justifyContent: "center", overflow: "auto" } });
  const img = h("img", { src: url("raw", { path: e.path }), alt: e.name, style: { maxWidth: "90%", maxHeight: "90%" } });
  area.append(img);
  const codeBox = h("pre", { style: { display: "none", margin: 0, padding: "12px", borderRadius: "12px", background: "var(--bg)", fontFamily: "var(--mono)", fontSize: "12px", maxHeight: "40vh", overflow: "auto", whiteSpace: "pre-wrap", overflowWrap: "anywhere" } });
  const chips = h("div", { class: "row-flex", style: { gap: "8px" } });
  const draw = () => {
    area.classList.toggle("dark", st.dark);
    Object.assign(img.style, st.zoom === "fit" ? { maxWidth: "90%", maxHeight: "90%", width: "", height: "" } : { maxWidth: "none", maxHeight: "none", width: img.naturalWidth * 2 + "px" });
    codeBox.style.display = st.code ? "block" : "none";
    chips.replaceChildren(chip(t("Fit"), st.zoom === "fit", () => { st.zoom = "fit"; draw(); }, null, "grow sm"), chip("200%", st.zoom === "2", () => { st.zoom = "2"; draw(); }, null, "grow sm"),
      chip(t("Dark back"), st.dark, () => { st.dark = !st.dark; draw(); }, null, "grow sm"),
      chip(t("See code"), !!st.code, async () => { if (st.code) st.code = null; else { st.code = (await get("text", { path: e.path })).content; codeBox.textContent = st.code; } draw(); }, null, "grow sm"));
  };
  draw();
  root.append(header(e.name, t("{size} · a drawing, sharp at any size", { size: bytes(e.size) }), null),
    h("div", { class: "scroll", style: { padding: "14px 20px 30px", maxWidth: "760px", width: "100%", marginInline: "auto" } },
      h("section", { class: "card", style: { padding: "14px" } }, area, chips, codeBox,
        h("div", { class: "row-flex" }, btn(t("Download"), () => download(e.path), "flex", "download"), btn(t("Edit code"), () => go(`edit/${e.path}`), "flex", "file-code")))));
  return { el: root };
}

// ---------- sound ----------
// A music player: the songs of the same folder play one after another, with shuffle, repeat, speed, a sleep timer,
// volume and Home Assistant speakers. Changing song keeps playing in place (no page reload); the address follows.
const SPEEDS = [1, 1.25, 1.5, 2, 0.5, 0.75];
const extOf = (n) => (n.includes(".") ? n.split(".").pop().toUpperCase() : "");
let volumeNow = 1;

async function folderOf(e, kind) {
  // Opened from Photos: swiping goes through those photos, in that order.
  if (kind === "image" && S.gallery?.some((x) => x.path === e.path)) return S.gallery;
  try {
    const r = await get("list", { path: parentOf(e.path) });
    const hide = !S.prefs.show_hidden;
    const list = sortEntries((r.entries || []).filter((x) => !x.dir && x.kind === kind && !x.protected && !(hide && x.name.startsWith("."))));
    return list.length ? list : [e];
  } catch { return [e]; }
}

function soundViewer(e, pop = false) {
  const tablet = isTablet() && !pop;
  const root = h("div", { class: (pop ? "pop-in" : "screen") + " mplayer" + (tablet ? " wide" : "") });
  const audio = h("audio", { preload: "metadata" });
  audio.volume = volumeNow;
  let list = [e], idx = 0, shuffle = false, repeat = "off", sleepAt = 0, sleepEnd = false, sleepTick = 0, order = [0];
  const cur = () => list[idx];
  let at0 = 0;

  // Picture: the song's own cover when it has one, else the sound's shape.
  const art = h("div", { class: "mart" });
  const nameEl = h("h2", { class: "mname" });
  const metaEl = h("div", { class: "mmeta" });
  const seek = h("input", { type: "range", min: "0", max: "1000", step: "1", value: "0", class: "mseek", "aria-label": t("Position") });
  const tL = h("span"), tR = h("span");
  const playB = h("button", { class: "mplay", "aria-label": t("Play") }, icon("play", 30, 0));
  const shuffleB = ibtn(t("Shuffle"), "shuffle", () => { shuffle = !shuffle; makeOrder(); draw(); }, { class: "bare round" });
  const repeatB = ibtn(t("Repeat"), "repeat", () => { repeat = { off: "all", all: "one", one: "off" }[repeat]; draw(); }, { class: "bare round" });
  const prevB = ibtn(t("Previous"), "skip-previous", () => step(-1), { class: "round mside" });
  const nextB = ibtn(t("Next"), "skip-next", () => step(1), { class: "round mside" });
  const speedB = btn("1×", () => { const i = (SPEEDS.indexOf(audio.playbackRate) + 1) % SPEEDS.length; audio.playbackRate = SPEEDS[i]; draw(); }, "sm");
  const sleepB = btn(t("Sleep"), () => sleepSheet(), "sm", "sleep-timer");
  const volB = btn("", () => volumeSheet(), "sm", "volume-up");
  const upnext = h("div", { class: "mqueue", role: "list" });
  const queueHead = h("div", { class: "mqhead" }, h("h2", null, t("Up next")), h("span", { class: "muted" }));

  const fmt2 = (s) => (isFinite(s) ? fmt(s) : "0:00");
  function makeOrder() {
    order = list.map((_, i) => i);
    if (shuffle) { const rest = order.filter((i) => i !== idx); for (let i = rest.length - 1; i > 0; i--) { const j = Math.floor(Math.random() * (i + 1)); [rest[i], rest[j]] = [rest[j], rest[i]]; } order = [idx, ...rest]; }
  }
  const nextIndex = (dir) => {
    const at = order.indexOf(idx);
    const n = at + dir;
    if (n < 0) return repeat === "all" ? order[order.length - 1] : null;
    if (n >= order.length) return repeat === "all" ? order[0] : null;
    return order[n];
  };
  function load(i, play) {
    idx = i;
    const x = cur();
    audio.src = url("raw", { path: x.path });
    if (play) audio.play().catch(() => {});
    if (i !== at0 || play) showing(x.path);
    at0 = i;
    const ttl = root.querySelector(".head .nm");
    if (ttl) ttl.textContent = ttl.title = ttl.dataset.name = x.name;
    // The cover, when the song has one; otherwise the sound tile.
    art.replaceChildren(h("div", { class: "mart-ph" }, waveArt(), h("div", { class: "mart-ic" }, icon("music", 46, 0.3))));
    const img = h("img", { alt: "", src: url("video/still", { path: x.path, w: 640 }), class: "mart-img" });
    img.onload = () => art.replaceChildren(img);
    if ("mediaSession" in navigator) {
      navigator.mediaSession.metadata = new MediaMetadata({ title: x.name.replace(/\.[^.]+$/, ""), artist: prettyPath(parentOf(x.path)), artwork: [{ src: url("video/still", { path: x.path, w: 512 }), sizes: "512x512", type: "image/jpeg" }] });
    }
    draw(); drawQueue();
  }
  function step(dir) {
    if (dir < 0 && audio.currentTime > 4) { audio.currentTime = 0; return; }
    const n = nextIndex(dir);
    if (n != null) load(n, true);
  }
  const waveArt = () => {
    const bars = 26;
    return h("div", { class: "mwave", "aria-hidden": "true" }, Array.from({ length: bars }, (_, i) => h("span", { style: { height: Math.round(18 + 70 * Math.abs(Math.sin(i * 0.9) * Math.cos(i * 0.31))) + "%" } })));
  };
  function draw() {
    const x = cur();
    nameEl.textContent = x.name.replace(/\.[^.]+$/, "");
    metaEl.textContent = [extOf(x.name), bytes(x.size), list.length > 1 ? t("{n} of {total}", { n: idx + 1, total: list.length }) : ""].filter(Boolean).join(" · ");
    const d = audio.duration || 0;
    if (document.activeElement !== seek) seek.value = d ? String(Math.round((audio.currentTime / d) * 1000)) : "0";
    seek.style.setProperty("--p", (d ? (audio.currentTime / d) * 100 : 0) + "%");
    tL.textContent = fmt2(audio.currentTime);
    tR.textContent = d ? "−" + fmt2(d - audio.currentTime) : "0:00";
    playB.replaceChildren(icon(audio.paused ? "play" : "pause", 30, 0));
    playB.setAttribute("aria-label", audio.paused ? t("Play") : t("Pause"));
    shuffleB.classList.toggle("on", shuffle); shuffleB.setAttribute("aria-pressed", String(shuffle));
    repeatB.classList.toggle("on", repeat !== "off"); repeatB.replaceChildren(icon(repeat === "one" ? "repeat-one" : "repeat", 20, 0.22));
    repeatB.setAttribute("aria-label", { off: t("Repeat: off"), all: t("Repeat: all"), one: t("Repeat: this song") }[repeat]);
    prevB.disabled = nextIndex(-1) == null && audio.currentTime <= 4;
    nextB.disabled = nextIndex(1) == null;
    speedB.lastChild.textContent = audio.playbackRate + "×";
    const left = sleepAt ? Math.max(0, Math.ceil((sleepAt - Date.now()) / 60000)) : 0;
    sleepB.lastChild.textContent = sleepEnd ? t("Sleep: end of song") : sleepAt ? t("Sleep in {n} min", { n: left }) : t("Sleep");
    sleepB.classList.toggle("on", !!(sleepAt || sleepEnd));
    volB.lastChild.textContent = Math.round(audio.volume * 100) + "%";
    volB.firstChild.replaceWith(icon(audio.volume === 0 ? "mute" : "volume-up", 18));
  }
  function drawQueue() {
    const ahead = [];
    for (let k = 1, n = idx; k <= list.length - 1; k++) { n = order[(order.indexOf(idx) + k) % order.length]; if (order.indexOf(idx) + k >= order.length && repeat !== "all") break; ahead.push(n); }
    const show = tablet ? [idx, ...ahead] : ahead.slice(0, 3);
    queueHead.lastChild.textContent = list.length > 1 ? (tablet ? t("{n} songs", { n: list.length }) : t("from this folder")) : "";
    upnext.replaceChildren(...(show.length ? show.map((i) => {
      const x = list[i], here = i === idx;
      return h("button", { class: "mqrow" + (here ? " here" : ""), role: "listitem", onclick: () => (here ? (audio.paused ? audio.play() : audio.pause()) : load(i, true)) },
        h("span", { class: "tile k-sound", style: { width: "40px", height: "40px" } }, icon(here ? (audio.paused ? "play" : "pause") : "music", 20, 0.3)),
        h("span", { class: "mqtxt" }, h("b", null, x.name.replace(/\.[^.]+$/, "")), h("small", null, [extOf(x.name), bytes(x.size)].join(" · "))));
    }) : [h("div", { class: "muted", style: { fontSize: "13px", padding: "6px 4px" } }, list.length > 1 ? t("That's the last song. Turn on Repeat to start again.") : t("No other songs in this folder."))]));
    queueHead.hidden = list.length <= 1 && !tablet;
  }
  async function sleepSheet() {
    const pick = await ask(t("Stop playing after…"), null, [
      { label: t("15 minutes"), value: 15, icon: "sleep-timer" }, { label: t("30 minutes"), value: 30, icon: "sleep-timer" },
      { label: t("1 hour"), value: 60, icon: "sleep-timer" }, { label: t("The end of this song"), value: "end", icon: "music" },
      ...(sleepAt || sleepEnd ? [{ label: t("Turn off the sleep timer"), value: "off", icon: "close" }] : []),
    ]);
    if (pick == null) return;
    sleepEnd = pick === "end"; sleepAt = typeof pick === "number" ? Date.now() + pick * 60000 : 0;
    clearInterval(sleepTick);
    if (sleepAt) sleepTick = setInterval(() => { if (Date.now() >= sleepAt) { audio.pause(); sleepAt = 0; clearInterval(sleepTick); toast(t("Sleep timer: stopped playing.")); } draw(); }, 15000);
    draw();
  }
  function volumeSheet() {
    sheet((close) => {
      const r = h("input", { type: "range", min: "0", max: "100", step: "1", value: String(Math.round(audio.volume * 100)), class: "mvol", "aria-label": t("Volume") });
      const v = h("b", null, Math.round(audio.volume * 100) + "%");
      r.oninput = () => { audio.volume = volumeNow = +r.value / 100; v.textContent = r.value + "%"; draw(); };
      return [sheetTitle(t("Volume")), h("div", { class: "row-flex", style: { gap: "12px" } }, icon("volume-down", 22), r, icon("volume-up", 22), v), btn(t("Done"), close, "primary big")];
    });
  }
  ["timeupdate", "play", "pause", "loadedmetadata", "ratechange", "volumechange"].forEach((ev) => audio.addEventListener(ev, () => { draw(); if (ev === "play" || ev === "pause") drawQueue(); }));
  audio.addEventListener("ended", () => {
    if (sleepEnd) { sleepEnd = false; draw(); return; }
    if (repeat === "one") { audio.currentTime = 0; audio.play(); return; }
    const n = nextIndex(1);
    if (n != null) load(n, true); else draw();
  });
  playB.onclick = () => (audio.paused ? audio.play() : audio.pause());
  seek.oninput = () => { const d = audio.duration || 0; tL.textContent = fmt2((+seek.value / 1000) * d); };
  seek.onchange = () => { const d = audio.duration || 0; audio.currentTime = (+seek.value / 1000) * d; seek.blur(); };
  if ("mediaSession" in navigator) {
    const ms = navigator.mediaSession;
    try {
      ms.setActionHandler("play", () => audio.play()); ms.setActionHandler("pause", () => audio.pause());
      ms.setActionHandler("previoustrack", () => step(-1)); ms.setActionHandler("nexttrack", () => step(1));
      ms.setActionHandler("seekto", (d) => { audio.currentTime = d.seekTime; });
    } catch {}
  }

  const player = h("section", { class: "card mcard" },
    art,
    h("div", { class: "minfo" }, nameEl, metaEl),
    h("div", { class: "mbar" }, seek, h("div", { class: "mtimes" }, tL, tR)),
    h("div", { class: "mctl" }, shuffleB, prevB, playB, nextB, repeatB));
  const extras = h("div", { class: "mextras" }, speedB, sleepB, volB);
  const cast = castBtn(cur, audio);
  if (!tablet && !pop) extras.append(cast);
  const queue = h("section", { class: tablet ? "card mside-panel" : "mqueue-wrap" }, queueHead, upnext);
  if (pop) {
    root.append(popHead(e.name, prettyPath(parentOf(e.path)), cast, () => ({ path: cur().path, at: audio.currentTime, playing: !audio.paused })), art,
      h("div", { class: "minfo" }, nameEl, metaEl), h("div", { class: "mbar" }, seek, h("div", { class: "mtimes" }, tL, tR)), h("div", { class: "mctl" }, shuffleB, prevB, playB, nextB, repeatB), extras, audio);
  } else root.append(header(e.name, prettyPath(parentOf(e.path)), tablet ? cast : null, "music"),
    h("div", { class: "scroll mbody" }, tablet
      ? h("div", { class: "mwide" }, h("div", { class: "mmain" }, (player.append(extras), player)), queue)
      : [player, extras, queue], audio));
  load(0, false);
  const was = pop ? { at: 0, playing: true } : resumeAt(e.path);
  if (was?.at) audio.addEventListener("loadedmetadata", () => { audio.currentTime = was.at; }, { once: true });
  if (was?.playing) audio.play().catch(() => {});
  const unkey = spaceKey(() => (audio.paused ? audio.play() : audio.pause()));
  folderOf(e, "sound").then((l) => { list = l; idx = Math.max(0, list.findIndex((x) => x.path === e.path)); makeOrder(); draw(); drawQueue(); });
  return { el: root, cleanup: () => { unkey(); audio.pause(); clearInterval(sleepTick); if ("mediaSession" in navigator) navigator.mediaSession.metadata = null; } };
}

/** The space bar starts and stops what is playing, as in other players. */
function spaceKey(toggle) {
  const on = (ev) => { if (ev.key !== " " || document.querySelector(".sheet-wrap") || ev.target.closest?.("input:not([type=range]), textarea, button")) return; ev.preventDefault(); toggle(); };
  window.addEventListener("keydown", on);
  return () => window.removeEventListener("keydown", on);
}

// ---------- video ----------
// Browsers play MP4/WebM with H.264, VP9 or AV1 by themselves. Anything else (MKV, AVI, WMV, MPEG, HEVC on most
// browsers…) is converted on the fly by the App and played with our own controls, which can jump anywhere.
const PLAYS = { h264: 'avc1.640028', vp8: "vp8", vp9: "vp09.00.10.08", av1: "av01.0.05M.08", hevc: "hvc1.1.6.L93.B0", mpeg4: "mp4v.20.9", theora: "theora" };
const SOUNDS = new Set(["aac", "mp3", "opus", "vorbis", "flac", null, undefined]);
const fmt = (s) => { s = Math.max(0, Math.floor(s || 0)); const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), x = String(s % 60).padStart(2, "0"); return h ? `${h}:${String(m).padStart(2, "0")}:${x}` : `${m}:${x}`; };

function videoViewer(e, pop = false) {
  const tablet = isTablet();
  const v = h("video", { playsinline: true, preload: "metadata", class: "vplayer" });
  const big = h("button", { class: "vbig", "aria-label": t("Play") }, icon("play", 28, 0));
  const seek = h("input", { type: "range", min: "0", max: "1000", step: "1", value: "0", class: "vseek", "aria-label": t("Position") });
  const time = h("span", { class: "vtime" }, "0:00");
  const qBadge = h("span", { class: "vbadge", hidden: true });
  const playB = ibtn(t("Play"), "play", () => toggle(), { class: "round vctl" });
  const backB = ibtn(t("Back 10 seconds"), "replay-10", () => jump(-10), { class: "round vctl" });
  const fwdB = ibtn(t("Forward 10 seconds"), "forward-10", () => jump(10), { class: "round vctl" });
  const muteB = ibtn(t("Sound"), "volume-up", () => { v.muted = !v.muted; paint(); }, { class: "round vctl" });
  const subB = ibtn(t("Subtitles"), "subtitles", () => pickSubs(), { class: "round vctl", attrs: { hidden: true } });
  const speedB = h("button", { class: "vpill vctl", onclick: () => { const i = (SPEEDS.indexOf(v.playbackRate) + 1) % SPEEDS.length; v.playbackRate = SPEEDS[i]; paint(); } }, "1×");
  const qualB = h("button", { class: "vpill vctl", hidden: true, onclick: () => pickQuality() }, "720p");
  const pipB = document.pictureInPictureEnabled ? ibtn(t("Picture in picture"), "picture-in-picture", () => (document.pictureInPictureElement ? document.exitPictureInPicture() : v.requestPictureInPicture()).catch(() => {}), { class: "round vctl" }) : null;
  const fullB = ibtn(t("Full screen"), "expand", () => (document.fullscreenElement ? document.exitFullscreen() : stage.requestFullscreen ? stage.requestFullscreen().catch(() => {}) : v.webkitEnterFullscreen?.()), { class: "round vctl" });
  const bar = h("div", { class: "vover-bar" }, seek, h("div", { class: "vrow" }, tablet ? [playB, backB, fwdB] : null, time, h("span", { class: "grow" }), tablet ? [muteB, subB, speedB, qualB, pipB, pop ? null : fullB] : null));
  const stage = h("div", { class: "vstage" }, v, big, h("div", { class: "vover" }, bar));
  const cast = castBtn(() => e, v, () => ({ at: now(), direct: !converting }));
  const tools = tablet ? null : h("div", { class: "vtools" }, backB, fwdB, h("span", { class: "grow" }), qualB, speedB, subB, pipB, pop ? null : cast, pop ? null : fullB);
  const chips = h("div", { class: "vchips" });
  const note = h("div", { class: "note bad", hidden: true });
  const more = h("div", { class: "vmore", role: "list" });
  const dir = parentOf(e.path);
  const shotB = canUpload(dir) ? btn(t("Save a picture of this moment"), () => snapshot(), "sm", "camera-photo") : null;
  const actions = h("div", { class: "vactions" }, btn(t("Download"), () => download(e.path), "sm", "download"), canEdit(e.path) ? btn(t("Share"), () => shareLink(e.path), "sm", "share") : null, shotB,
);
  const about = h("section", { class: "card vabout" }, h("h2", { class: "sub" }, t("About this video")), chips, note);
  const moreCard = h("section", { class: "card vmore-card", hidden: true }, h("h2", { class: "sub" }, t("More in {place}", { place: nameOf(dir) || prettyPath(dir) })), more);
  const root = pop ? h("div", { class: "pop-in" }, popHead(e.name, prettyPath(dir), cast, () => ({ path: e.path, at: now(), playing: !v.paused })), stage, tools, note)
    : h("div", { class: "screen vplayer-page" + (tablet ? " wide" : "") }, header(e.name, prettyPath(dir), tablet ? cast : null, "video"),
    h("div", { class: "scroll vbody" }, tablet
      ? h("div", { class: "vwide" }, h("div", { class: "vmain" }, stage, actions), h("div", { class: "vsidecol" }, about, moreCard))
      : [stage, tools, about, actions, moreCard]));

  let info = null, converting = false, offset = 0, quality = tablet ? 1080 : 720, dragging = false, subs = [], subOn = null, hideT = 0;
  const dur = () => (converting ? info?.duration || 0 : v.duration || info?.duration || 0);
  const now = () => (converting ? offset : 0) + (v.currentTime || 0);
  const toggle = () => (v.paused ? v.play().catch(() => {}) : v.pause());
  const jump = (s) => { const to = Math.max(0, Math.min(dur() || 1e9, now() + s)); if (converting) from(to); else v.currentTime = to; };
  function paint() {
    const d = dur(), n = now();
    if (!dragging) seek.value = d ? String(Math.round((n / d) * 1000)) : "0";
    seek.style.setProperty("--p", (d ? (n / d) * 100 : 0) + "%");
    time.textContent = `${fmt(dragging ? (+seek.value / 1000) * d : n)} / ${fmt(d)}`;
    const ic = v.paused ? "play" : "pause";
    playB.replaceChildren(icon(ic, 20, 0)); playB.setAttribute("aria-label", v.paused ? t("Play") : t("Pause"));
    big.hidden = !v.paused;
    muteB.replaceChildren(icon(v.muted ? "mute" : "volume-up", 20, 0));
    speedB.textContent = v.playbackRate + "×";
    qualB.textContent = quality + "p"; qualB.hidden = !converting;
    qBadge.textContent = quality + "p"; qBadge.hidden = !converting;
    subB.hidden = !subs.length; subB.classList.toggle("on", !!subOn);
  }
  // Controls on the picture fade away while it plays, and come back with a touch or a move.
  const wake = () => { stage.classList.remove("idle"); clearTimeout(hideT); hideT = setTimeout(() => { if (!v.paused) stage.classList.add("idle"); }, 3000); };
  ["pointermove", "pointerdown", "focusin"].forEach((ev) => stage.addEventListener(ev, wake));
  v.addEventListener("click", () => { if (stage.classList.contains("idle")) return wake(); toggle(); });
  big.onclick = toggle;
  ["timeupdate", "play", "pause", "loadedmetadata", "ratechange", "volumechange"].forEach((ev) => v.addEventListener(ev, () => { paint(); if (ev === "pause") stage.classList.remove("idle"); if (ev === "play") wake(); }));
  seek.addEventListener("input", () => { dragging = true; paint(); });
  seek.addEventListener("change", () => { dragging = false; const to = (+seek.value / 1000) * dur(); if (converting) from(to); else v.currentTime = to; });

  const direct = () => { converting = false; v.src = url("raw", { path: e.path }); paint(); };
  const playsHere = (i) => {
    if (!i?.probed) return true;
    const ext = e.name.split(".").pop().toLowerCase();
    const box = ["mp4", "m4v", "mov", "webm"].includes(ext) ? (ext === "webm" ? "video/webm" : "video/mp4") : null;
    const codec = PLAYS[i.video];
    if (!box || !codec || !SOUNDS.has(i.audio)) return false;
    return v.canPlayType(`${box}; codecs="${codec}"`) !== "";
  };
  function from(at, play = true) {
    converting = true; offset = at;
    const copy = info?.video === "h264" && (info?.pix_fmt === "yuv420p" || !info?.pix_fmt) && (info?.height || 0) <= quality;
    const rate = v.playbackRate;
    v.src = url("video/stream", { path: e.path, start: at.toFixed(1), h: quality, copy: copy ? "true" : "false" });
    v.playbackRate = rate;
    if (subOn) showSub(subOn);
    if (play) v.play().catch(() => {});
    paint();
  }
  async function pickQuality() {
    const q = await ask(t("Picture quality"), t("Lower is lighter on your Home Assistant."), [480, 720, 1080].map((x) => ({ label: x + "p", value: x, icon: x === quality ? "check" : "tv" })));
    if (q) { quality = q; from(now()); }
  }
  function showSub(id) {
    [...v.querySelectorAll("track")].forEach((x) => x.remove());
    subOn = id;
    if (id) {
      const tr = h("track", { kind: "subtitles", default: true, srclang: (subs.find((s) => s.id === id)?.lang || "und").slice(0, 3), label: subs.find((s) => s.id === id)?.label || "", src: url("video/sub", { path: e.path, id, start: converting ? offset.toFixed(1) : "0" }) });
      v.append(tr);
      tr.addEventListener("load", () => { tr.track.mode = "showing"; });
      tr.track.mode = "showing";
    }
    paint();
  }
  async function pickSubs() {
    const id = await ask(t("Subtitles"), null, [{ label: t("Off"), value: "off", icon: subOn ? "close" : "check" }, ...subs.map((s) => ({ label: s.label || s.lang || t("Subtitles"), value: s.id, icon: s.id === subOn ? "check" : "subtitles" }))]);
    if (id) showSub(id === "off" ? null : id);
  }
  function snapshot() {
    if (!v.videoWidth) return toast(t("Start the video first."), { bad: true });
    const c = h("canvas", { width: v.videoWidth, height: v.videoHeight });
    c.getContext("2d").drawImage(v, 0, 0);
    c.toBlob(async (blob) => {
      if (!blob) return toast(t("Couldn't take the picture."), { bad: true });
      const s = Math.floor(now()), stamp = `${Math.floor(s / 60)}m${String(s % 60).padStart(2, "0")}s`;
      const file = new File([blob], `${e.name.replace(/\.[^.]+$/, "")} ${stamp}.jpg`, { type: "image/jpeg" });
      try { await addFiles([file], dir); toast(t("Saved next to the video.")); } catch (er) { fail(er); }
    }, "image/jpeg", 0.92);
  }
  v.addEventListener("error", () => {
    if (!converting && info?.can_convert) return from(0);
    note.hidden = false;
    note.replaceChildren(icon("warning", 18), converting ? t("This video couldn't be played. Try a lower quality, or download it.") : t("Your browser can't play this video. Download it to watch it."));
  });

  const was = pop ? { at: 0, playing: true } : resumeAt(e.path);
  const start = () => {
    if (playsHere(info) || !info?.can_convert) {
      direct();
      if (was?.at) v.addEventListener("loadedmetadata", () => { v.currentTime = was.at; }, { once: true });
      if (was?.playing) v.play().catch(() => {});
    } else from(was?.at || 0, was ? was.playing : false);
  };
  get("video/info", { path: e.path }).then((i) => {
    info = i;
    const chip = (txt, cls = "") => h("span", { class: "vchip " + cls }, txt);
    chips.replaceChildren(...[
      i.width && i.height ? chip(`${i.width} × ${i.height}`, "k") : null,
      i.duration ? chip(fmt(i.duration)) : null,
      i.video ? chip([String(i.video).toUpperCase(), i.audio ? String(i.audio).toUpperCase() : ""].filter(Boolean).join(" · ")) : null,
      chip(bytes(e.size)),
    ].filter(Boolean));
    start();
  }).catch(() => start());
  const unkey = spaceKey(toggle);
  get("video/subs", { path: e.path }).then((r) => { subs = r.tracks || []; paint(); }).catch(() => {});
  folderOf(e, "video").then((l) => {
    const others = l.filter((x) => x.path !== e.path).slice(0, tablet ? 6 : 4);
    if (!others.length) return;
    moreCard.hidden = false;
    more.replaceChildren(...others.map((x) => h("button", { class: "vmrow", role: "listitem", onclick: () => go(`view/${x.path}`, { replace: true }) },
      h("span", { class: "vthumb" }, h("img", { alt: "", loading: "lazy", src: url("video/still", { path: x.path, w: 320 }), onerror: (ev) => ev.target.remove() })),
      h("span", { class: "vmtxt" }, h("b", null, x.name), h("small", null, bytes(x.size))))));
  });
  paint();
  return { el: root, cleanup: () => { unkey(); clearTimeout(hideT); v.pause(); v.removeAttribute("src"); v.load(); if (document.pictureInPictureElement === v) document.exitPictureInPicture().catch(() => {}); } };
}

// ---------- PDF ----------
function pdfViewer(e) {
  const root = h("div", { class: "screen" });
  const pages = h("div", { style: { padding: "14px 12px 100px" } });
  const info = h("span", { class: "muted", style: { fontSize: "14px", whiteSpace: "nowrap" } }, t("Opening…"));
  let doc = null, scale = 1.25, current = 1;
  const render = async () => {
    pages.replaceChildren();
    for (let n = 1; n <= doc.numPages; n++) {
      const c = h("canvas", { class: "pdfpage", "data-page": n, "aria-label": t("Page {n}", { n }) });
      pages.append(c);
    }
    const obs = new IntersectionObserver((list) => list.forEach(async (en) => {
      if (!en.isIntersecting) return;
      const c = en.target;
      const n = +c.dataset.page;
      current = n;
      info.textContent = t("Page {a} of {b}", { a: n, b: doc.numPages });
      if (c.dataset.done) return;
      c.dataset.done = "1";
      const page = await doc.getPage(n);
      const vp = page.getViewport({ scale: scale * (window.devicePixelRatio || 1) });
      c.width = vp.width;
      c.height = vp.height;
      c.style.width = vp.width / (window.devicePixelRatio || 1) + "px";
      await page.render({ canvasContext: c.getContext("2d"), viewport: vp }).promise;
    }), { root: pages.parentElement, rootMargin: "400px" });
    pages.querySelectorAll("canvas").forEach((c) => obs.observe(c));
  };
  const jumpTo = (n) => pages.querySelector(`[data-page="${Math.min(Math.max(1, n), doc.numPages)}"]`)?.scrollIntoView({ behavior: "smooth" });
  const find = async () => {
    const q = await import("../ui.js").then((u) => u.askText(t("Find in PDF"), t("Words"), "", t("Find")));
    if (!q || !doc) return;
    for (let n = current; n <= doc.numPages; n++) {
      const tc = await (await doc.getPage(n)).getTextContent();
      if (tc.items.map((i) => i.str).join(" ").toLowerCase().includes(q.toLowerCase())) return jumpTo(n), toast(t("Found on page {n}.", { n }));
    }
    toast(t("Not found after this page."));
  };
  root.append(header(e.name, bytes(e.size), ibtn(t("Download"), "download", () => download(e.path))),
    h("div", { class: "row-flex wrap", style: { padding: "10px 20px 0", gap: "8px" } }, info, h("div", { class: "grow" }),
      ibtn(t("Previous page"), "chevron-left", () => jumpTo(current - 1), { tone: 0 }), ibtn(t("Next page"), "chevron-right", () => jumpTo(current + 1), { tone: 0 }),
      ibtn(t("Smaller"), "minus", () => { scale = Math.max(0.5, scale - 0.25); render(); }), ibtn(t("Bigger"), "plus", () => { scale = Math.min(4, scale + 0.25); render(); }),
      ibtn(t("Find in PDF"), "search", find)),
    h("div", { class: "scroll" }, pages));
  import("pdfjs-dist").then(async (pdfjs) => {
    pdfjs.GlobalWorkerOptions.workerSrc = new URL("pdf.worker.min.mjs", location.href.split("#")[0]).toString();
    doc = await pdfjs.getDocument({ url: url("raw", { path: e.path }), isEvalSupported: false, enableXfa: false }).promise;
    info.textContent = t("Page {a} of {b}", { a: 1, b: doc.numPages });
    render();
  }).catch((er) => { info.textContent = t("This PDF can't be shown."); console.warn(er); });
  return { el: root, cleanup: () => { try { doc?.loadingTask?.destroy?.(); } catch {} } };
}

// ---------- Word, Excel and PowerPoint: a look-only preview ----------
/** Viewers of files that are text too get a button to the code editor: in the header, or on its own line on a phone. */
function codeButton(e, tools) {
  if (!e.editable) return null;
  const run = () => go(`edit/${e.path}`, { replace: true });
  if (isTablet()) return ibtn(t("Open in the code editor"), "file-code", run);
  tools.hidden = false;
  tools.append(btn(t("Open in the code editor"), run, "sm", "file-code"));
  return null;
}
const toolLine = () => h("div", { class: "row-flex", style: { gap: "8px", justifyContent: "flex-end", padding: "10px 20px 0" }, hidden: true });

function mdViewer(e) {
  const root = h("div", { class: "screen" });
  const box = h("div", { class: "md-page" }, h("div", { class: "empty" }, t("Opening…")));
  const tools = toolLine();
  root.append(header(e.name, prettyPath(parentOf(e.path)), [codeButton(e, tools), ibtn(t("Download"), "download", () => download(e.path))], "md"), tools, h("div", { class: "scroll" }, box));
  (async () => {
    const f = await guarded(() => get("text", { path: e.path }));
    if (!f) return goBack();
    const m = await import("./markdown.js");
    box.replaceChildren(m.markdownView(f.content, e.path, async (path) => { try { openEntry({ ...(await get("entry", { path })), path }); } catch (er) { fail(er); } }),
      f.cut ? h("div", { class: "muted" }, t("First part only")) : null);
  })().catch((er) => box.replaceChildren(h("div", { class: "empty" }, icon("warning", 48, 0.3), t(er.message))));
  return { el: root };
}

function officeViewer(e) {
  const ext = e.name.toLowerCase().split(".").pop();
  if (ext === "csv" || ext === "tsv") return csvViewer(e);
  const root = h("div", { class: "screen" });
  const box = h("div", { class: "office-box" }, h("div", { class: "empty" }, t("Opening…")));
  // Bigger / Smaller (Word only) sit on their own line, so the name at the top is never squeezed.
  const tools = toolLine();
  root.append(header(e.name, bytes(e.size), ibtn(t("Download"), "download", () => download(e.path))), tools, h("div", { class: "scroll" }, box));
  let undo = () => {};
  (async () => {
    if (e.size > 80e6) throw new Error(t("This file is too big to preview. Download it to open it."));
    const buf = await (await fetch(url("raw", { path: e.path }))).arrayBuffer();
    const m = await import("./office.js");
    if (ext.startsWith("doc")) await m.wordView(buf, box, (zoom) => { tools.hidden = false; tools.append(ibtn(t("Smaller"), "minus", () => zoom(-1)), ibtn(t("Bigger"), "plus", () => zoom(1))); });
    else if (ext.startsWith("xls")) await m.sheetView(buf, box);
    else undo = (await m.slidesView(buf, box)) || undo;
  })().catch((er) => box.replaceChildren(h("div", { class: "empty" }, icon("warning", 48, 0.3), er.message && !/zip|central directory|end of/i.test(er.message) ? er.message : t("This file can't be shown. Download it to open it."),
    btn(t("Download"), () => download(e.path), "primary", "download"))));
  return { el: root, cleanup: () => undo() };
}

/** CSV as a table you can change: tap a cell, type, and save. */
function csvViewer(e) {
  const root = h("div", { class: "screen" });
  const box = h("div", { class: "office-box" }, h("div", { class: "empty" }, t("Opening…")));
  const tools = toolLine();
  let table = null;
  const save = ibtn(t("Save"), "save", () => table?.save(), { class: "primary" });
  const undo = ibtn(t("Undo"), "undo", () => table?.undo());
  save.hidden = undo.hidden = true;
  // Leaving with changes that aren't saved asks first, as in the code editor.
  const leave = async (then) => {
    if (table?.dirty()) {
      const a = await ask(t("Save your changes?"), t("You changed {name}.", { name: e.name }), [{ label: t("Save"), value: "save", cls: "primary" }, { label: t("Don't save"), value: "drop", cls: "danger" }, { label: t("Keep editing"), value: null }]);
      if (!a || (a === "save" && !(await table.save()))) return;
    }
    then();
  };
  const toCode = () => leave(() => go(`edit/${e.path}`, { replace: true }));
  const code = !e.editable ? null : isTablet() ? ibtn(t("Open in the code editor"), "file-code", toCode) : (tools.append(btn(t("Open in the code editor"), toCode, "sm", "file-code")), tools.hidden = false, null);
  root.append(h("div", { class: "pad" }, h("div", { class: "row-flex head" }, backBtn(() => leave(goBack)),
    h("div", { class: "grow ttl" }, h("h1", { class: "title small nm", title: e.name, "data-name": e.name }, e.name), h("span", { class: "muted" }, bytes(e.size))),
    undo, save, code, isTablet() ? ibtn(t("Download"), "download", () => download(e.path)) : null, pageMenu("table", [isTablet() ? null : { label: t("Download"), icon: "download", run: () => download(e.path) }]))),
    tools, h("div", { class: "scroll" }, box));
  const warn = (ev) => { if (table?.dirty()) { ev.preventDefault(); ev.returnValue = ""; } };
  window.addEventListener("beforeunload", warn);
  (async () => {
    // Read by the server, so files saved by Excel in any language come out right.
    const f = await guarded(() => get("text", { path: e.path }));
    if (!f) return goBack();
    table = (await import("./table.js")).csvTable(f, box, { path: e.path, onState: (dirty) => { save.hidden = undo.hidden = !dirty; } });
  })().catch((er) => box.replaceChildren(h("div", { class: "empty" }, icon("warning", 48, 0.3), t(er.message))));
  return { el: root, cleanup: () => window.removeEventListener("beforeunload", warn) };
}

// ---------- drawings: DXF in full, DWG by its saved preview ----------
function drawingViewer(e) {
  const root = h("div", { class: "screen" });
  const isDxf = e.name.toLowerCase().endsWith(".dxf");
  const area = h("div", { style: { position: "relative", height: isTablet() ? "62vh" : "300px", borderRadius: "12px", background: "#13263D", overflow: "hidden", touchAction: "none" } });
  const chips = h("div", { class: "row-flex", style: { gap: "8px" } });
  const note = h("div", { class: "muted", style: { fontSize: "13px" } });
  const st = { layers: new Map(), measure: false, pts: [], vb: null, full: null, svg: null };

  const fit = () => { if (st.svg && st.full) { st.vb = { ...st.full }; setVb(); } };
  const setVb = () => st.svg.setAttribute("viewBox", `${st.vb.x} ${st.vb.y} ${st.vb.w} ${st.vb.h}`);
  const NS = "http://www.w3.org/2000/svg";
  const el = (tag, attrs) => { const n = document.createElementNS(NS, tag); for (const [k, v] of Object.entries(attrs)) n.setAttribute(k, v); return n; };

  async function dxf() {
    // DXF is read as it is; DWG is turned into DXF on the server first.
    const res = await fetch(url(isDxf ? "raw" : "dwg_dxf", { path: e.path }), { credentials: "same-origin" });
    if (!res.ok) {
      const err = new Error((await res.json().catch(() => ({}))).error || "This drawing can't be shown.");
      err.status = res.status;
      throw err;
    }
    const text = await res.text();
    const DxfParser = (await import("dxf-parser")).default;
    const d = new DxfParser().parseSync(text);
    const svg = el("svg", { width: "100%", height: "100%", "aria-label": e.name, role: "img", preserveAspectRatio: "xMidYMid meet" });
    const g = el("g", { transform: "scale(1,-1)", fill: "none", stroke: "#9FC3E8", "stroke-width": "1", "vector-effect": "non-scaling-stroke" });
    let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
    // m is the 2D matrix [a, b, c, d, e, f] from a block's own space to the drawing.
    let M = [1, 0, 0, 1, 0, 0];
    const mul = (m, n) => [m[0] * n[0] + m[2] * n[1], m[1] * n[0] + m[3] * n[1], m[0] * n[2] + m[2] * n[3], m[1] * n[2] + m[3] * n[3], m[0] * n[4] + m[2] * n[5] + m[4], m[1] * n[4] + m[3] * n[5] + m[5]];
    const grow = (x, y) => { const X = M[0] * x + M[2] * y + M[4], Y = M[1] * x + M[3] * y + M[5]; minX = Math.min(minX, X); minY = Math.min(minY, Y); maxX = Math.max(maxX, X); maxY = Math.max(maxY, Y); };
    const groups = new Map();
    const layerG = (name) => { if (!groups.has(name)) { const lg = el("g", { "data-layer": name }); groups.set(name, lg); g.append(lg); } return groups.get(name); };
    const blocks = d.blocks || {};
    const s = { "vector-effect": "non-scaling-stroke" };
    let count = 0;
    const LIMIT = 250000;
    // Points along a curved polyline piece (a "bulge" is the tangent of a quarter of its angle).
    const bulgePts = (a, b, bulge) => {
      if (!bulge) return [[b.x, b.y]];
      const ang = 4 * Math.atan(bulge), dx = b.x - a.x, dy = b.y - a.y, d = Math.hypot(dx, dy);
      if (!d) return [[b.x, b.y]];
      // The centre sits to the left of the chord for a turn to the left (positive bulge).
      const off = d / 2 / Math.tan(ang / 2), cx = (a.x + b.x) / 2 - (dy / d) * off, cy = (a.y + b.y) / 2 + (dx / d) * off;
      const r = Math.hypot(a.x - cx, a.y - cy), a0 = Math.atan2(a.y - cy, a.x - cx), n = Math.max(4, Math.ceil(Math.abs(ang) / 0.15)), out = [];
      for (let i = 1; i < n; i++) { const t2 = a0 + (ang * i) / n; out.push([cx + r * Math.cos(t2), cy + r * Math.sin(t2)]); }
      out.push([b.x, b.y]);
      return out;
    };
    const poly = (pts, closed, into) => { pts.forEach(([x, y]) => grow(x, y)); into.append(el(closed ? "polygon" : "polyline", { points: pts.map((p) => `${p[0]},${p[1]}`).join(" "), ...s })); };
    function draw(list, into, depth, inheritLayer) {
      for (const en of list || []) {
        if (++count > LIMIT) return;
        // Hidden parts (other states of a dynamic block) and empty text are not drawn.
        if (en.visible === false || ((en.type === "TEXT" || en.type === "MTEXT") && !String(en.text ?? "").trim())) continue;
        const target = into || layerG(en.layer && en.layer !== "0" ? en.layer : inheritLayer || "0");
        const t2 = en.type;
        if (t2 === "LINE" && en.vertices?.length >= 2) {
          const [a, b] = en.vertices; grow(a.x, a.y); grow(b.x, b.y);
          target.append(el("line", { x1: a.x, y1: a.y, x2: b.x, y2: b.y, ...s }));
        } else if ((t2 === "LWPOLYLINE" || t2 === "POLYLINE") && en.vertices?.length) {
          const v = en.vertices, pts = [[v[0].x, v[0].y]];
          const closed = !!(en.shape || en.closed);
          for (let i = 0; i < v.length - (closed ? 0 : 1); i++) pts.push(...bulgePts(v[i], v[(i + 1) % v.length], v[i].bulge));
          poly(pts, closed, target);
        } else if (t2 === "CIRCLE") {
          grow(en.center.x - en.radius, en.center.y - en.radius); grow(en.center.x + en.radius, en.center.y + en.radius);
          target.append(el("circle", { cx: en.center.x, cy: en.center.y, r: en.radius, ...s }));
        } else if (t2 === "ARC") {
          const a0 = en.startAngle, a1 = en.endAngle, r = en.radius, c = en.center;
          const p0 = [c.x + r * Math.cos(a0), c.y + r * Math.sin(a0)], p1 = [c.x + r * Math.cos(a1), c.y + r * Math.sin(a1)];
          let sweep = a1 - a0; if (sweep < 0) sweep += Math.PI * 2;
          grow(c.x - r, c.y - r); grow(c.x + r, c.y + r);
          target.append(el("path", { d: `M${p0[0]},${p0[1]} A${r},${r} 0 ${sweep > Math.PI ? 1 : 0} 1 ${p1[0]},${p1[1]}`, ...s }));
        } else if (t2 === "ELLIPSE" && en.center && en.majorAxisEndPoint) {
          const c = en.center, mj = en.majorAxisEndPoint, ra = Math.hypot(mj.x, mj.y), rb = ra * (en.axisRatio || 1), rot = Math.atan2(mj.y, mj.x);
          let s0 = en.startAngle ?? 0, s1 = en.endAngle ?? Math.PI * 2; if (s1 <= s0) s1 += Math.PI * 2;
          const n = Math.max(12, Math.ceil((s1 - s0) / 0.1)), pts = [];
          for (let i = 0; i <= n; i++) { const a = s0 + ((s1 - s0) * i) / n, x = ra * Math.cos(a), y = rb * Math.sin(a); pts.push([c.x + x * Math.cos(rot) - y * Math.sin(rot), c.y + x * Math.sin(rot) + y * Math.cos(rot)]); }
          poly(pts, false, target);
        } else if (t2 === "SPLINE") {
          const src = en.fitPoints?.length > 1 ? en.fitPoints : en.controlPoints;
          if (src?.length > 1) poly(src.map((p) => [p.x, p.y]), !!en.closed, target);
        } else if ((t2 === "TEXT" || t2 === "MTEXT") && en.text != null && (en.startPoint || en.position)) {
          const p = en.startPoint || en.position;
          grow(p.x, p.y);
          const rot = en.rotation ? ` rotate(${-en.rotation})` : "";
          const tx = el("text", { x: p.x, y: -p.y, transform: `scale(1,-1)`, fill: "#F2B84B", stroke: "none", "font-size": en.textHeight || en.height || 2.5, "font-family": "Inter, sans-serif" });
          if (rot) tx.setAttribute("transform", `scale(1,-1) rotate(${-en.rotation} ${p.x} ${-p.y})`);
          tx.textContent = String(en.text).replace(/\\P/g, " ").replace(/\{|\}|\\[A-Za-z][^;]*;/g, "");
          target.append(tx);
        } else if ((t2 === "INSERT" || t2 === "DIMENSION") && depth < 8) {
          // A block placed in the drawing (doors, furniture, symbols) or a dimension's picture.
          const b = blocks[t2 === "INSERT" ? en.name : en.block];
          if (!b?.entities?.length) continue;
          const base = b.position || { x: 0, y: 0 };
          const p = t2 === "INSERT" ? en.position || { x: 0, y: 0 } : { x: 0, y: 0 };
          const sx = t2 === "INSERT" ? en.xScale ?? 1 : 1, sy = t2 === "INSERT" ? en.yScale ?? 1 : 1, r = ((t2 === "INSERT" ? en.rotation : 0) || 0) * Math.PI / 180;
          const cols = Math.max(1, en.columnCount || 1), rows = Math.max(1, en.rowCount || 1);
          for (let ci = 0; ci < cols; ci++) for (let ri = 0; ri < rows; ri++) {
            const ox = p.x + ci * (en.columnSpacing || 0), oy = p.y + ri * (en.rowSpacing || 0);
            const local = mul(mul([1, 0, 0, 1, ox, oy], [Math.cos(r), Math.sin(r), -Math.sin(r), Math.cos(r), 0, 0]), mul([sx, 0, 0, sy, 0, 0], [1, 0, 0, 1, -base.x, -base.y]));
            const grp = el("g", { transform: `matrix(${local.join(",")})` });
            const keep = M;
            M = mul(M, local);
            draw(b.entities, grp, depth + 1, en.layer && en.layer !== "0" ? en.layer : inheritLayer);
            M = keep;
            target.append(grp);
          }
        }
      }
    }
    // Draw each top-level item on its own so its size is known, then fit to where the drawing
    // really is: items far away from everything else (stray objects) don't shrink the view.
    const boxes = [];
    for (const en of d.entities || []) {
      if (en.inPaperSpace) continue;
      minX = minY = Infinity; maxX = maxY = -Infinity;
      draw([en], null, 0, null);
      if (isFinite(minX)) boxes.push([minX, minY, maxX, maxY]);
    }
    minX = minY = Infinity; maxX = maxY = -Infinity;
    if (boxes.length) {
      const q = (arr, f) => arr[Math.min(arr.length - 1, Math.max(0, Math.floor(arr.length * f)))];
      const cx = boxes.map((b) => (b[0] + b[2]) / 2).sort((x, y) => x - y), cy = boxes.map((b) => (b[1] + b[3]) / 2).sort((x, y) => x - y);
      const [x0, x1, y0, y1] = [q(cx, 0.05), q(cx, 0.95), q(cy, 0.05), q(cy, 0.95)];
      const sizes = boxes.map((b) => Math.max(b[2] - b[0], b[3] - b[1])).sort((x, y) => x - y);
      const span = Math.max(x1 - x0, y1 - y0, q(sizes, 0.9));
      for (const b of boxes) {
        const mx = (b[0] + b[2]) / 2, my = (b[1] + b[3]) / 2;
        const far = mx < x0 - span * 2 || mx > x1 + span * 2 || my < y0 - span * 2 || my > y1 + span * 2;
        const huge = Math.max(b[2] - b[0], b[3] - b[1]) > span * 20;
        if (boxes.length > 10 && (far || huge)) continue;
        minX = Math.min(minX, b[0]); minY = Math.min(minY, b[1]); maxX = Math.max(maxX, b[2]); maxY = Math.max(maxY, b[3]);
      }
    }
    if (!isFinite(minX)) throw new Error(t("This drawing has nothing that can be shown here."));
    svg.append(g);
    const pad = Math.max(maxX - minX, maxY - minY) * 0.04;
    st.full = { x: minX - pad, y: -maxY - pad, w: maxX - minX + pad * 2, h: maxY - minY + pad * 2 };
    st.svg = svg;
    st.groups = groups;
    groups.forEach((_, k) => st.layers.set(k, true));
    area.replaceChildren(svg);
    fit();
    // Pan and zoom.
    let pan = null;
    svg.addEventListener("wheel", (ev) => { ev.preventDefault(); const f = ev.deltaY > 0 ? 1.15 : 1 / 1.15; const r = svg.getBoundingClientRect(); const mx = st.vb.x + ((ev.clientX - r.left) / r.width) * st.vb.w, my = st.vb.y + ((ev.clientY - r.top) / r.height) * st.vb.h; st.vb = { x: mx - (mx - st.vb.x) * f, y: my - (my - st.vb.y) * f, w: st.vb.w * f, h: st.vb.h * f }; setVb(); }, { passive: false });
    svg.addEventListener("pointerdown", (ev) => {
      if (st.measure) return measureAt(ev);
      pan = { x: ev.clientX, y: ev.clientY, vb: { ...st.vb } };
      svg.setPointerCapture(ev.pointerId);
    });
    svg.addEventListener("pointermove", (ev) => { if (!pan) return; const r = svg.getBoundingClientRect(); st.vb = { ...pan.vb, x: pan.vb.x - ((ev.clientX - pan.x) / r.width) * pan.vb.w, y: pan.vb.y - ((ev.clientY - pan.y) / r.height) * pan.vb.h }; setVb(); });
    svg.addEventListener("pointerup", () => (pan = null));
    note.textContent = t("{n} layers · drag to move, scroll or pinch to zoom", { n: groups.size });
  }

  function measureAt(ev) {
    const r = st.svg.getBoundingClientRect();
    const x = st.vb.x + ((ev.clientX - r.left) / r.width) * st.vb.w, y = -(st.vb.y + ((ev.clientY - r.top) / r.height) * st.vb.h);
    st.pts.push([x, y]);
    if (st.pts.length === 2) {
      const [[a, b], [c, d]] = st.pts;
      const dist = Math.hypot(c - a, d - b);
      note.textContent = t("Distance: {d} drawing units", { d: dist.toFixed(2) });
      const ln = el("line", { x1: a, y1: b, x2: c, y2: d, stroke: "#F2B84B", "stroke-width": 2, "vector-effect": "non-scaling-stroke", "stroke-dasharray": "6 4" });
      st.svg.querySelector("g").append(ln);
      st.pts = [];
    } else note.textContent = t("Now tap the second point.");
  }

  function layersSheet() {
    sheet(() => [sheetTitle(t("Layers")), [...st.layers.keys()].sort().map((k) => {
      const cb = h("input", { type: "checkbox", checked: st.layers.get(k) });
      cb.onchange = () => { st.layers.set(k, cb.checked); st.groups.get(k).style.display = cb.checked ? "" : "none"; };
      return h("label", { class: "row-flex", style: { minHeight: "40px", fontSize: "15px" } }, cb, k);
    })]);
  }

  let full = false;
  const drawChips = () => chips.replaceChildren(
    full ? chip(t("Layers"), false, layersSheet, "layers", "grow sm") : null,
    full ? chip(t("Measure"), st.measure, () => { st.measure = !st.measure; st.pts = []; note.textContent = st.measure ? t("Tap the first point.") : ""; drawChips(); }, "ruler", "grow sm") : null,
    full ? chip(t("Fit"), false, fit, "expand", "grow sm") : null);

  const showPreview = () => {
    const img = h("img", { src: url("dwg_preview", { path: e.path }), alt: e.name, style: { width: "100%", height: "100%", objectFit: "contain", background: "#fff" } });
    img.onerror = () => area.replaceChildren(h("div", { class: "empty", style: { color: "#E7E1D4" } }, icon("file-drawing", 48, 0.3), t("This drawing has no saved preview. Save it again in AutoCAD to add one.")));
    area.append(img);
    note.textContent = t("DWG files show the preview AutoCAD saves inside them. Save as DXF to see every line and layer here.");
  };
  area.replaceChildren(h("div", { class: "empty", style: { color: "#E7E1D4" } }, t(isDxf ? "Opening…" : "Reading the drawing…")));
  dxf().then(() => { full = true; drawChips(); }).catch((er) => {
    if (!isDxf) return (area.replaceChildren(), showPreview());
    area.replaceChildren(h("div", { class: "empty", style: { color: "#fff" } }, t(er.message)));
  });
  drawChips();
  root.append(header(e.name, bytes(e.size), ibtn(t("Download"), "download", () => download(e.path))),
    h("div", { class: "scroll", style: { padding: "14px 20px 30px", maxWidth: "1100px", width: "100%", marginInline: "auto" } },
      h("section", { class: "card", style: { padding: "12px", gap: "10px" } }, area, note, chips)));
  return { el: root };
}
