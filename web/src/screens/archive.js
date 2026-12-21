// Looking inside an archive and extracting all of it or just the ticked parts (the tablet ZIP mockup).
import { post } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, ibtn, btn, tile, bytes, sheet, sheetTitle , nameText } from "../ui.js";
import { canUpload, changed, parentOf } from "../state.js";
import { go } from "../main.js";
import { guarded, fail, prettyPath } from "../actions.js";
import { track } from "../jobs.js";
import { pageMenu } from "../help.js";

const kindOf = (name, dir) => {
  if (dir) return "folder";
  const e = name.toLowerCase().split(".").pop();
  if (["jpg", "jpeg", "png", "gif", "webp", "svg", "bmp"].includes(e)) return "image";
  if (["yaml", "yml", "json", "js", "py", "sh", "conf", "ini", "toml", "xml", "html", "css"].includes(e)) return "code";
  if (["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "flv", "m2ts", "mts"].includes(e)) return "video";
  if (["mp3", "wav", "ogg", "flac", "m4a"].includes(e)) return "sound";
  if (["zip", "rar", "7z", "tar", "gz"].includes(e)) return "zip";
  if (e === "pdf") return "pdf";
  if (["dwg", "dxf"].includes(e)) return "drawing";
  if (["key", "pem"].includes(e) || name.endsWith("secrets.yaml")) return "lock";
  return "file";
};

let unsafe = 0;
/** Top-level view of the entries: folders collapse to one line each. */
function topLevel(entries) {
  const seen = new Map();
  for (const e of entries) {
    // Entries that try to step outside ("../") or start at the drive root are never extracted, so not shown.
    if (/(^|[\\/])\.\.([\\/]|$)/.test(e.name) || /^([\\/]|[a-zA-Z]:)/.test(e.name)) {
      unsafe++;
      continue;
    }
    const clean = e.name.replace(/^\.?\//, "");
    const parts = clean.split("/").filter(Boolean);
    if (!parts.length) continue;
    const top = parts[0];
    const isDir = parts.length > 1 || e.dir;
    const cur = seen.get(top) || { name: top + (isDir ? "/" : ""), size: 0, dir: isDir, files: 0 };
    cur.size += e.size;
    if (!e.dir) cur.files++;
    seen.set(top, cur);
  }
  return [...seen.values()];
}

export function archivePanel(entry, dir, opts = {}) {
  const st = { data: null, password: "", chosen: null, error: null };
  const box = h("aside", { class: "aside", "aria-label": t("Inside {name}", { name: entry.name }), style: opts.compact ? null : { width: "100%", alignSelf: "stretch" } });

  async function load() {
    try {
      st.data = await guarded(() => post("archive/list", { path: entry.path, password: st.password }));
      unsafe = 0;
      st.items = topLevel(st.data.entries);
      st.unsafe = unsafe;
      st.chosen = new Set(st.items.map((i) => i.name).filter((n) => kindOf(n, false) !== "lock"));
      st.error = null;
    } catch (e) {
      st.error = e;
    }
    draw();
  }

  const askPassword = () =>
    sheet((close) => {
      const i = h("input", { type: "password", autocomplete: "off", "aria-label": t("Password") });
      const ok = () => { st.password = i.value; close(); load(); };
      i.addEventListener("keydown", (e) => e.key === "Enter" && ok());
      return [sheetTitle(t("This archive needs a password")), h("label", { class: "field" }, t("Password"), i), btn(t("Open"), ok, "primary big", "lock-open")];
    });

  async function extract(dest, onlyChosen, newFolder) {
    try {
      const entries = onlyChosen && st.chosen.size < st.items.length ? [...st.chosen] : null;
      const r = await post("archive/extract", { path: entry.path, dest, password: st.password, entries, new_folder: newFolder });
      track(r.job, { onDone: (res) => { changed(); if (res?.dest) go(`files/${res.dest}`); } });
    } catch (e) { fail(e); }
  }

  function chooseDest() {
    // A simple picker: extract into a new folder named after the archive, or right here.
    sheet((close) => [
      sheetTitle(t("Extract to…")),
      btn(t("A new folder named after it"), () => { close(); extract(dir, true, true); }, "big", "folder-add"),
      btn(t("This folder ({where})", { where: prettyPath(dir) }), () => { close(); extract(dir, true, false); }, "big", "folder"),
    ]);
  }

  function draw() {
    const head = h("div", { class: "row-flex", style: { gap: "12px" } }, tile("zip", 48, 24),
      h("div", { class: "grow" }, h("h2", null, entry.name),
        h("div", { class: "muted", style: { fontSize: "13px" } }, st.data ? `${bytes(entry.size)} · ${t("{n} files", { n: st.data.files })} · ${entry.name.split(".").pop().toUpperCase()}` : bytes(entry.size))),
      opts.onClose ? ibtn(t("Close"), "close", opts.onClose, { class: "bare" }) : null);
    if (st.error) {
      const needs = st.error.details?.needs_password;
      box.replaceChildren(head, h("div", { class: "note " + (needs ? "warn" : "bad") }, icon(needs ? "key" : "warning", 18), t(st.error.message)), needs ? btn(t("Type the password"), askPassword, "primary", "key") : null);
      return;
    }
    if (!st.data) {
      box.replaceChildren(head, h("div", { class: "muted" }, t("Looking inside…")));
      return;
    }
    const d = st.data;
    const safe = d.fits
      ? h("div", { class: "note ok" }, icon("check", 18), t("Checked: safe to extract, fits on this drive"))
      : h("div", { class: "note bad" }, icon("warning", 18), t("It needs {need}, but only {free} is free.", { need: bytes(d.total), free: bytes(d.free) }));
    const list = h("div", { class: "inside", style: { display: "flex", flexDirection: "column", gap: "2px" } },
      st.items.map((i) => {
        const k = kindOf(i.name, i.dir);
        const cb = h("input", { type: "checkbox", checked: st.chosen.has(i.name) });
        cb.onchange = () => { cb.checked ? st.chosen.add(i.name) : st.chosen.delete(i.name); draw(); };
        return h("label", null, cb, h("span", { class: `k-${k}`, style: { background: "none", display: "flex" } }, icon({ folder: "folder", code: "file-code", lock: "lock", image: "image" }[k] || "file", 18, 0.3)),
          h("span", { class: "grow aname" }, nameText(i.name)), h("span", { class: "muted asize" }, k === "lock" ? t("Protected") : i.dir ? "" : bytes(i.size)));
      }));
    const n = st.chosen.size;
    const writable = canUpload(dir);
    box.replaceChildren(head, safe,
      st.unsafe ? h("div", { class: "note warn" }, icon("warning", 18), t("{n} unsafe entries will be skipped (they try to write outside the folder).", { n: st.unsafe })) : null,
      h("div", { style: { fontSize: "14px", fontWeight: 600 } }, t("Inside")), list,
      d.truncated ? h("div", { class: "muted", style: { fontSize: "12px" } }, t("Only the first 200,000 entries are shown.")) : null,
      // The buttons stay put at the bottom while the list moves under them.
      writable ? h("div", { class: "archive-actions" },
        btn(n === st.items.length ? t("Extract all here") : t("Extract {n} selected here", { n }), () => extract(dir, true, false), "dark", null),
        h("div", { class: "row-flex" }, btn(t("Extract to…"), chooseDest, "flex"), btn(t("Into a new folder"), () => extract(dir, true, true), "flex")))
        : h("div", { class: "note warn archive-actions" }, icon("info", 18), t("You can look inside, but not extract here.")));
    box.querySelector(".dark")?.toggleAttribute("disabled", n === 0 || !d.fits);
  }

  draw();
  load();
  return box;
}

/** Full screen on phones: back, title and the same panel. */
export function archiveScreen(entry) {
  const dir = parentOf(entry.path);
  return h("div", { class: "screen" },
    h("div", { class: "pad" }, h("div", { class: "row-flex head" }, ibtn(t("Back"), "arrow-left", () => history.back(), { class: "bare" }), h("h1", { class: "title small grow" }, t("Look inside")), pageMenu("archive"))),
    h("div", { class: "archive-page" }, Object.assign(archivePanel(entry, dir), { className: "aside fill" })));
}
