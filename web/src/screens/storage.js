// Storage map: what takes the space, as a plain ranked list you can step into, the biggest files with
// their usual menu, and copies of the same file.
import { get, post } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, ibtn, chip, btn, tile, bytes, sheet, sheetTitle, swap } from "../ui.js";
import { S, rootLabel, parentOf } from "../state.js";
import { tabbar, go, goBack, isTablet } from "../main.js";
import { pageMenu, networkFolderGuide } from "../help.js";
import { fail, prettyPath, deletePaths, moreSheet } from "../actions.js";
import { track } from "../jobs.js";
import { placeIcon } from "./browse.js";

// The last answer for each folder, so stepping back up shows it at once.
const seen = new Map();

export function storageScreen(tail) {
  const path = tail || S.me.roots[0]?.id || "";
  const placeId = path.split("/")[0];
  const tablet = isTablet();
  const root = h("div", { class: "screen" });
  let data = seen.get(path) || null;
  const pct = (n, of) => (of > 0 ? Math.max(0.5, Math.min(100, (n / of) * 100)) : 0);
  const share = (n, of) => { if (!(of > 0)) return ""; const v = (n / of) * 100; return n > 0 && v < 1 ? "<1%" : `${Math.round(v)}%`; };

  /** Where you are inside the map: each part goes back up. */
  function crumbs() {
    const parts = path.split("/");
    return h("nav", { class: "crumbs", "aria-label": t("Where you are") },
      parts.map((p, i) => {
        const to = parts.slice(0, i + 1).join("/");
        const label = i === 0 ? rootLabel(p) : p;
        return i < parts.length - 1 ? [h("a", { href: `#storage/${encodeURI(to)}`, onclick: (ev) => { ev.preventDefault(); go(`storage/${to}`, { replace: true }); } }, label), icon("chevron-right", 14, 0)] : h("b", null, label);
      }));
  }

  /** The drive in one bar: this folder, everything else on the drive, and what is free. */
  function summary() {
    const other = Math.max(0, data.total - data.free - data.used);
    return h("section", { class: "card smap-sum" },
      h("div", { class: "big" }, t("{name} uses {size}", { name: path.includes("/") ? data.name : rootLabel(placeId), size: bytes(data.used) })),
      h("div", { class: "muted" }, t("{files} files · {free} free on the drive", { files: data.files.toLocaleString(document.documentElement.lang), free: bytes(data.free) })),
      h("div", { class: "kbar", role: "img", "aria-label": t("{used} of {total} used", { used: bytes(data.total - data.free), total: bytes(data.total) }) },
        h("div", { style: { width: `${pct(data.used, data.total)}%`, background: "var(--accent)" } }),
        h("div", { style: { width: `${pct(other, data.total)}%`, background: "var(--muted)" } })),
      h("div", { class: "klegend" },
        h("span", null, h("i", { style: { background: "var(--accent)" } }), `${t("This folder")} `, h("b", null, bytes(data.used))),
        h("span", null, h("i", { style: { background: "var(--muted)" } }), `${t("Everything else")} `, h("b", null, bytes(other))),
        h("span", null, h("i", { class: "free" }), `${t("Free")} `, h("b", null, bytes(data.free)))),
      data.partial ? h("div", { class: "note warn" }, icon("info", 18), t("This folder is very big, so only part of it was measured.")) : null);
  }

  /** The map itself: every folder as a block sized by the space it takes. Tap a block to step into it. */
  function treemap() {
    const items = data.groups.filter((g) => g.size > 0).slice(0, 24);
    const box = h("div", { class: "tmap", role: "list", "aria-label": t("Storage map") });
    if (!items.length) return null;
    const TONES = ["k-folder", "k-image", "k-zip", "k-video", "k-drawing", "k-sound", "k-lock", "k-file"];
    // Squarified layout (Bruls et al.): blocks stay close to square, so names stay readable.
    const total = items.reduce((n, g) => n + g.size, 0);
    const out = [];
    const worst = (row, side, scale) => {
      const s = row.reduce((n, g) => n + g.size * scale, 0);
      let w = 0;
      for (const g of row) { const a = g.size * scale; w = Math.max(w, (side * side * a) / (s * s), (s * s) / (side * side * a)); }
      return w;
    };
    const place = (row, rect, scale) => {
      const s = row.reduce((n, g) => n + g.size * scale, 0);
      const wide = rect.w >= rect.h;
      const thick = wide ? s / rect.h : s / rect.w;
      let at = 0;
      for (const g of row) {
        const len = (g.size * scale) / thick;
        out.push(wide ? { g, x: rect.x, y: rect.y + at, w: thick, h: len } : { g, x: rect.x + at, y: rect.y, w: len, h: thick });
        at += len;
      }
      return wide ? { x: rect.x + thick, y: rect.y, w: rect.w - thick, h: rect.h } : { x: rect.x, y: rect.y + thick, w: rect.w, h: rect.h - thick };
    };
    // Lay out on a 100 × 60 grid (the box keeps that shape), then place in percent.
    let rect = { x: 0, y: 0, w: 100, h: tablet ? 50 : 70 };
    const scale = (rect.w * rect.h) / total;
    let rest = [...items], row = [];
    while (rest.length) {
      const side = Math.min(rect.w, rect.h), next = [...row, rest[0]];
      if (!row.length || worst(next, side, scale) <= worst(row, side, scale)) { row = next; rest.shift(); }
      else { rect = place(row, rect, scale); row = []; }
    }
    if (row.length) place(row, rect, scale);
    const H = tablet ? 50 : 70;
    out.forEach(({ g, x, y, w, h: hh }, i) => {
      const here = g.name === "(files here)";
      const name = here ? t("Files in this folder") : g.name;
      const small = w < (tablet ? 14 : 24) || hh * (100 / H) < 18;
      box.append(h("button", {
        class: `tblock ${here ? "k-file" : TONES[i % TONES.length]}${small ? " small" : ""}`, role: "listitem", disabled: here,
        title: `${name} · ${bytes(g.size)} · ${share(g.size, data.used)}`, "aria-label": here ? `${name}, ${bytes(g.size)}` : t("Look inside {name}", { name }) + `, ${bytes(g.size)}`,
        style: { left: `${x}%`, top: `${(y / H) * 100}%`, width: `${w}%`, height: `${(hh / H) * 100}%` },
        onclick: here ? null : () => go(`storage/${g.path}`, { replace: true }),
      }, small ? null : [h("span", { class: "tn" }, name), h("span", { class: "ts" }, `${bytes(g.size)} · ${share(g.size, data.used)}`)]));
    });
    box.style.aspectRatio = `100 / ${H}`;
    return h("section", { class: "card smap-map" }, h("h2", { class: "sub" }, t("Storage map")), box,
      h("div", { class: "muted", style: { fontSize: "12px" } }, t("Bigger block, more space. Tap a block to look inside.")));
  }

  /** Folders by size, biggest first. Tap one to look inside it here; the folder button opens it. */
  function folders() {
    const rows = data.groups.filter((g) => g.size > 0);
    const top = rows[0]?.size || 1;
    return h("section", { class: "card smap-list" },
      h("h2", { class: "sub" }, t("What takes the space")),
      rows.length ? rows.map((g) => {
        const here = g.name === "(files here)";
        const name = here ? t("Files in this folder") : g.name;
        return h("div", { class: "srow" },
          h("button", { class: "grow sbody", disabled: here, onclick: () => go(`storage/${g.path}`, { replace: true }), "aria-label": here ? name : t("Look inside {name}", { name }) },
            tile(here ? "file" : "folder", 40, 20),
            h("div", { class: "grow", style: { display: "flex", flexDirection: "column", gap: "5px", minWidth: 0 } },
              h("div", { class: "row-flex", style: { gap: "8px" } }, h("span", { class: "name grow" }, name), h("b", { class: "sz" }, bytes(g.size)), h("span", { class: "muted pc" }, share(g.size, data.used))),
              h("div", { class: "sbar" }, h("div", { style: { width: `${pct(g.size, top)}%` } })))),
          ibtn(t("Open {name}", { name }), "folder", () => go(`files/${g.path}`), { class: "bare" }));
      }) : h("div", { class: "muted" }, t("This folder is empty.")),
      data.more ? h("div", { class: "muted", style: { fontSize: "13px" } }, t("+{n} more", { n: data.more })) : null);
  }

  /** The biggest files, each with its usual menu (open its folder, download, delete…). */
  function biggest() {
    return h("section", { class: "card smap-list" },
      h("h2", { class: "sub" }, t("Biggest files")),
      data.biggest.length ? data.biggest.slice(0, 12).map((f) => {
        const e = { ...f, dir: false };
        return h("div", { class: "srow" },
          h("button", { class: "grow sbody", onclick: () => moreSheet(e, ""), "aria-label": t("More for {name}", { name: f.name }) },
            tile(f.kind, 40, 20),
            h("div", { class: "grow", style: { display: "flex", flexDirection: "column", gap: "2px", minWidth: 0 } },
              h("span", { class: "name" }, f.name), h("span", { class: "muted meta" }, prettyPath(f.where))),
            h("b", { class: "sz" }, bytes(f.size))));
      }) : h("div", { class: "muted" }, t("No files here.")));
  }

  function copies() {
    return h("section", { class: "card", style: { padding: "14px" } }, h("div", { class: "row-flex", style: { gap: "12px" } },
      tile("folder", 44, 22, "copy"),
      h("div", { class: "grow" }, h("div", { style: { fontSize: "15px", fontWeight: 600 } }, t("Copies of the same file")), h("div", { class: "muted", style: { fontSize: "13px" } }, t("Find files saved more than once"))),
      btn(t("Look"), findCopies, "sm")));
  }

  function draw() {
    let body;
    if (!data) body = h("div", { class: "empty" }, t("Measuring…"));
    else if (tablet) {
      body = h("div", { class: "smap-cols" },
        h("div", { class: "col" }, summary(), treemap(), folders()),
        h("div", { class: "col" }, biggest(), copies()));
    } else body = [summary(), treemap(), folders(), biggest(), copies()];
    swap(root,
      h("div", { class: "pad" },
        h("div", { class: "row-flex head" },
          ibtn(t("Back"), "arrow-left", () => (path.includes("/") ? go(`storage/${parentOf(path)}`, { replace: true }) : goBack()), { class: "bare" }),
          h("div", { class: "grow ttl" }, h("h1", { class: "title small" }, t("Storage map")), crumbs()), pageMenu("storage")),
        h("div", { class: "chips" }, S.me.roots.map((r) => chip(t(r.label), r.id === placeId, () => go(`storage/${r.id}`, { replace: true }), placeIcon(r.id))))),
      h("div", { class: "scroll", style: { padding: tablet ? "0 28px 120px" : "0 20px 110px", display: "flex", flexDirection: "column", gap: "14px" } }, body),
      tabbar("files"));
  }

  const findCopies = () => post("duplicates", { root: placeId }).then((r) => track(r.job, { onDone: showCopies, doneMsg: t("Finished looking for copies.") })).catch(fail);
  const showCopies = (res) =>
    sheet(() => [
      sheetTitle(t("{size} in copies", { size: bytes(res.wasted) }), t("{n} files are saved more than once", { n: res.files })),
      res.groups.length ? res.groups.slice(0, 50).map((g) => h("div", { class: "card", style: { padding: "12px", gap: "6px" } },
        h("div", { style: { fontWeight: 600, fontSize: "14px" } }, bytes(g.size) + " × " + g.paths.length),
        g.paths.map((p, i) => h("div", { class: "row-flex", style: { fontSize: "13px" } }, h("span", { class: "grow", style: { overflowWrap: "anywhere" } }, prettyPath(p)),
          i > 0 ? btn(t("Delete"), () => deletePaths([p]), "sm danger") : h("span", { class: "badge" }, t("Keep")))))) : h("div", { class: "empty" }, t("No copies found.")),
    ]);

  draw();
  const ctrl = new AbortController();
  get("storage", { root: path }, { signal: ctrl.signal })
    .then((d) => { const same = data && JSON.stringify(data) === JSON.stringify(d); data = d; seen.set(path, d); if (seen.size > 30) seen.delete(seen.keys().next().value); if (!same) draw(); })
    .catch((e) => { fail(e); if (!data) go("files"); });
  return { el: root, cleanup: () => ctrl.abort() };
}
