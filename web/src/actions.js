// What you can do with files, shared by every screen.
import { get, post, url, ApiError } from "./api.js";
import { t, isRtl } from "./i18n.js";
import { h, icon, btn, chip, toggle, sheet, sheetTitle, toast, ask, askText, tile, bytes, when } from "./ui.js";
import { S, changed, canEdit, canUpload, parentOf, nameOf, rootLabel } from "./state.js";
import { track } from "./jobs.js";
import { go, savePrefs } from "./main.js";

export const errMsg = (e) => t(e?.message || "Something went wrong.");
export const fail = (e) => e?.name !== "AbortError" && toast(errMsg(e), { bad: true, ms: 7000 });

/** Run something; if the file is protected, ask the admin to confirm it's them, then try again. */
export async function guarded(fn) {
  try {
    return await fn();
  } catch (e) {
    if (e instanceof ApiError && e.status === 423 && e.details?.path) {
      if (await unlock(e.details.path)) return guarded(fn);
      return undefined;
    }
    throw e;
  }
}

// ---------- protected files ----------
export function unlock(path) {
  return new Promise((res) => {
    let done = false;
    sheet((close) => {
      let needCode = false;
      const pw = h("input", { type: "password", placeholder: t("Password"), autocomplete: "current-password", "aria-label": t("Your Home Assistant password") });
      const code = h("input", { inputmode: "numeric", placeholder: "123456", autocomplete: "one-time-code", "aria-label": t("Code") });
      const codeField = h("label", { class: "field", style: { display: "none" } }, t("The code from your authenticator app"), code);
      const msg = h("div");
      const go_ = async () => {
        msg.replaceChildren();
        try {
          const r = await post("unlock", needCode ? { path, code: code.value.trim() } : { path, password: pw.value });
          if (r.needs_code) {
            needCode = true;
            codeField.style.display = "";
            code.focus({ preventScroll: true });
            return;
          }
          done = true;
          close();
          res(true);
        } catch (e) {
          msg.replaceChildren(h("div", { class: "note bad" }, icon("warning", 18), errMsg(e)));
        }
      };
      pw.addEventListener("keydown", (e) => e.key === "Enter" && go_());
      code.addEventListener("keydown", (e) => e.key === "Enter" && go_());
      return [
        h("div", { class: "tile k-lock", style: { width: "72px", height: "72px", borderRadius: "22px", alignSelf: "center" } }, icon("lock", 36, 0.3)),
        h("div", { style: { display: "flex", flexDirection: "column", gap: "6px", textAlign: "center" } },
          h("h1", null, t("{name} is protected", { name: nameOf(path) })),
          h("span", { class: "muted", style: { fontSize: "15px", lineHeight: "21px" } }, t("It holds passwords and keys. Confirm it is you to open it."))),
        h("label", { class: "field" }, t("Your Home Assistant password"), pw),
        codeField,
        msg,
        btn(t("Unlock for 10 minutes"), go_, "primary big", "lock-open"),
        btn(t("Cancel"), () => close(), "big"),
        h("div", { class: "row-flex muted", style: { fontSize: "13px", lineHeight: "18px", alignItems: "flex-start" } }, icon("history", 18),
          t("It locks again by itself, and opening it is noted in the activity log.")),
      ];
    }, { onclose: () => !done && res(false) });
  });
}

// ---------- opening ----------
const VIEWABLE = new Set(["image", "svg", "video", "sound", "pdf", "office", "drawing", "zip"]);
/** Which viewer opens a file, or null when it opens in the code editor (or can only be downloaded). */
export const viewerOf = (e) => (/\.(md|markdown)$/i.test(e.name) ? "md" : /\.log(\.(\d+|old|fault|bak|txt))?$/i.test(e.name) ? "log" : VIEWABLE.has(e.kind) ? e.kind : null);
/** Opened straight from an archive, a backup or a server: kept only for a while, and only to look at. */
export const isPeek = (path) => path.startsWith("peek/");

export function openEntry(e, { gallery = null } = {}) {
  if (e.dir) return go(`files/${e.path}`);
  S.gallery = gallery;
  if (!isPeek(e.path)) post("recent", { path: e.path, what: e.editable && !viewerOf(e) ? "Edited" : "Opened" }).catch(() => {});
  if (e.protected) {
    (async () => {
      const st = await get("entry", { path: e.path });
      if (st.unlocked || (await unlock(e.path))) openEntry({ ...e, protected: false });
    })().catch(fail);
    return;
  }
  // Photos, videos and music open in a small window over the page; its full screen button gives them the whole page.
  if (["image", "video", "sound"].includes(viewerOf(e)) && !S.autoShow) return go(`pop/${e.path}`);
  if (viewerOf(e)) return go(`view/${e.path}`);
  if (e.editable) return go(`edit/${e.path}`);
  if (isPeek(e.path)) toast(t("This kind of file can't be shown here, so it is downloaded."));
  download(e.path);
}

/** Open one file from inside an archive or backup, or from a server, without copying it to a folder first. */
let peeking = false;
export async function peek(what, size = 0) {
  if (peeking) return;
  if (size > 2e9) return toast(t("This file is too big to open from here. Copy it to a folder first."), { bad: true, ms: 7000 });
  peeking = true;
  const slow = setTimeout(() => toast(t("Opening…"), { ms: 3000 }), 400);
  const end = () => { peeking = false; clearTimeout(slow); };
  try {
    const r = await guarded(() => post("peek", what));
    if (!r) return end();
    track(r.job, { quick: true, quiet: true, onStop: end, onDone: async (res) => {
      end();
      try { openEntry({ ...(await get("entry", { path: res.path })), path: res.path }); } catch (e) { fail(e); }
    } });
  } catch (e) { end(); fail(e); }
}

/** Fetch a server's file once more and show that newer one instead (someone changed it there). */
export async function again(server, how) {
  try {
    const r = await post("peek", { net: server.id, path: server.path });
    track(r.job, { quick: true, quiet: true, onDone: (res) => go(`${how}/${res.path}`, { replace: true }) });
  } catch (e) { fail(e); }
}

/** After things were renamed or moved: favourites, recent files and tags follow on the server, so read them again. */
export async function afterMove() {
  const [p] = await Promise.all([get("prefs").catch(() => null), import("./tags.js").then((m) => m.loadTags())]);
  if (p) S.prefs = p;
  changed();
}

export function download(path) {
  guarded(async () => {
    // Ask first so a protected file prompts for the password instead of failing silently.
    await get("entry", { path });
    const a = h("a", { href: url("download", { path }), download: "" });
    document.body.append(a);
    a.click();
    a.remove();
  }).catch(fail);
}

// ---------- making and naming ----------
export async function newFolder(dir) {
  const name = await askText(t("New folder"), t("Name"), t("New folder"), t("Make it"));
  if (!name) return;
  try { await post("mkdir", { path: dir, name }); changed(); } catch (e) { fail(e); }
}

export async function newFile(dir) {
  const name = await askText(t("New file"), t("Name"), "notes.txt", t("Make it"));
  if (!name) return;
  try { const r = await post("newfile", { path: dir, name }); go(`edit/${r.path}`); } catch (e) { fail(e); }
}

export async function renameOne(path) {
  const name = await askText(t("Rename"), t("New name"), nameOf(path), t("Rename"));
  if (!name || name === nameOf(path)) return;
  try { await guarded(() => post("rename", { path, name })); await afterMove(); } catch (e) { fail(e); }
}

/** Rename many files at once (the Rename mockup). */
export function renameMany(paths) {
  const st = { mode: "date_number", text: "", start: 1, find: "", replace: "", case: "title", at_end: false };
  sheet((close) => {
    const prev = h("div", { style: { display: "flex", flexDirection: "column", gap: "8px" } });
    const fields = h("div", { style: { display: "flex", gap: "10px" } });
    const modes = h("div", { class: "row-flex wrap", style: { gap: "8px" } });
    let timer;
    const refresh = () => {
      clearTimeout(timer);
      timer = setTimeout(async () => {
        try {
          const r = await post("rename_many", { paths, ...st, dry_run: true });
          prev.replaceChildren(h("div", { class: "row-flex" }, h("h2", { class: "sub" }, t("How they will look")), r.preview.length > 4 ? h("span", { class: "muted", style: { fontSize: "13px" } }, t("+{n} more", { n: r.preview.length - 4 })) : null),
            r.preview.slice(0, 4).map((p) => h("div", { class: "job" },
              h("span", { class: "muted", style: { fontSize: "12px", textDecoration: "line-through" } }, p.old),
              h("span", { style: { fontSize: "14px", fontWeight: 600, color: p.clash ? "var(--bad-fg)" : "" } }, p.new, p.clash ? " · " + t("name taken") : ""))));
        } catch (e) { prev.replaceChildren(h("div", { class: "note bad" }, errMsg(e))); }
      }, 200);
    };
    const inp = (label, key, type = "text") => {
      const i = h("input", { value: st[key], type, "aria-label": label });
      i.addEventListener("input", () => { st[key] = type === "number" ? +i.value || 1 : i.value; refresh(); });
      return h("label", { class: "field flex" }, label, i);
    };
    const drawFields = () => {
      fields.replaceChildren(...(st.mode === "date_number" || st.mode === "number" ? [inp(t("Start with"), "text"), inp(t("Number from"), "start", "number")]
        : st.mode === "add" ? [inp(t("Words to add"), "text"), h("label", { class: "field" }, t("At the end"), toggle(st.at_end, t("At the end"), (v) => { st.at_end = v; refresh(); }))]
        : st.mode === "replace" ? [inp(t("Find"), "find"), inp(t("Replace with"), "replace")]
        : [h("div", { class: "row-flex wrap", style: { gap: "8px" } }, [["title", t("Title Case")], ["upper", "ABC"], ["lower", "abc"]].map(([v, l]) => chip(l, st.case === v, () => { st.case = v; drawFields(); refresh(); }, null, "sm")))]));
    };
    const drawModes = () => modes.replaceChildren(...[["date_number", t("Date + number")], ["number", t("Numbers")], ["add", t("Add words")], ["replace", t("Replace words")], ["case", t("Capital letters")]]
      .map(([m, l]) => chip(l, st.mode === m, () => { st.mode = m; drawModes(); drawFields(); refresh(); }, null, "sm")));
    drawModes();
    drawFields();
    refresh();
    return [
      sheetTitle(t("Rename {n} files", { n: paths.length }), t("Selected in {where}", { where: prettyPath(parentOf(paths[0])) })),
      modes, fields, prev,
      btn(t("Rename {n} files", { n: paths.length }), async () => {
        try {
          const r = await post("rename_many", { paths, ...st });
          close();
          S.selection.clear();
          S.selecting = false;
          await afterMove();
          toast(t("Renamed {n} files.", { n: paths.length }), { ms: 15000, action: { label: t("Undo"), run: () => undoRename(r.undo) } });
        } catch (e) { fail(e); }
      }, "primary big", "pencil"),
      h("div", { class: "muted", style: { fontSize: "13px", textAlign: "center" } }, t("Changed your mind? Undo stays in the bar for a while.")),
    ];
  });
}

async function undoRename(undo) {
  for (const u of undo || []) await post("rename", u).catch(() => {});
  await afterMove();
}

// ---------- deleting (to the bin, with undo) ----------
export async function deletePaths(paths) {
  if (!S.me.bin_enabled) {
    const ok = await ask(t("Delete for good?"), t("The recycle bin is off, so this can't be undone."), [{ label: t("Delete for good"), value: true, cls: "danger", icon: "bin" }, { label: t("Cancel"), value: false }]);
    if (!ok) return;
  }
  try {
    await guarded(() => post("delete", { paths }));
    S.selection.clear();
    S.selecting = false;
    changed();
    toast(paths.length === 1 ? t("Moved to the bin.") : t("{n} items moved to the bin.", { n: paths.length }), S.me.bin_enabled ? { action: { label: t("Undo"), run: () => undoDelete(paths) }, ms: 9000 } : {});
  } catch (e) { fail(e); }
}

async function undoDelete(paths) {
  const b = await get("bin");
  const ids = b.items.filter((i) => paths.includes(i.from)).map((i) => i.id);
  if (ids.length) await post("bin/restore", { ids });
  changed();
}

// ---------- copy, cut, paste ----------
export function copyPaths(paths, op = "copy") {
  S.clipboard = { op, paths: [...paths] };
  S.selection.clear();
  S.selecting = false;
  changed();
}

export async function paste(dest, clip = S.clipboard) {
  if (!clip) return;
  try {
    let conflict = "keep_both";
    const c = await post("conflicts", { op: clip.op, sources: clip.paths, dest });
    if (c.names.length) {
      const a = await ask(t("{n} already there", { n: c.names.length }), c.names.slice(0, 3).join(", "), [
        { label: t("Keep both"), value: "keep_both", cls: "primary" },
        ...(canEdit(dest) ? [{ label: t("Replace them"), value: "replace" }] : []),
        { label: t("Skip them"), value: "skip" },
      ]);
      if (!a) return;
      conflict = a;
    }
    const r = await guarded(() => post("transfer", { op: clip.op, sources: clip.paths, dest, conflict }));
    if (clip === S.clipboard && clip.op === "move") S.clipboard = null;
    const op = clip.op;
    track(r.job, {
      quiet: true,
      onDone: (res) => {
        op === "move" ? afterMove() : changed();
        const placed = res?.placed || [];
        const where = prettyPath(dest);
        const msg = op === "move" ? t("Moved {n} to {place}.", { n: placed.length, place: where }) : t("Copied {n} to {place}.", { n: placed.length, place: where });
        // Undo: copies go to the bin; moved things go back where they were.
        toast(msg, placed.length ? { ms: 12000, action: { label: t("Undo"), run: () => post("transfer/undo", { op, placed })
          .then((u) => { toast(op === "move" ? t("Put back where it was.") : t("The copies are in the bin.")); afterMove(); return u; })
          .catch(fail) } } : {});
      },
    });
    changed();
  } catch (e) { fail(e); }
}

// ---------- archives ----------
export function makeArchive(paths, dest) {
  const st = { format: "zip", password: "", name: paths.length === 1 ? nameOf(paths[0]).replace(/\.[^.]+$/, "") : rootLabel(dest.split("/")[0]) };
  sheet((close) => {
    const fmts = h("div", { class: "row-flex", style: { gap: "8px" } });
    const draw = () => fmts.replaceChildren(...[["zip", "ZIP"], ["7z", "7z"], ["tar.gz", "TAR.GZ"]].map(([v, l]) => chip(l, st.format === v, () => { st.format = v; draw(); }, null, "grow")));
    draw();
    const name = h("input", { value: st.name, "aria-label": t("Name") });
    const pw = h("input", { type: "password", autocomplete: "new-password", placeholder: t("No password"), "aria-label": t("Password") });
    return [
      sheetTitle(t("Make an archive"), t("{n} items", { n: paths.length })),
      h("label", { class: "field" }, t("Name"), name), fmts,
      h("label", { class: "field" }, t("Password (ZIP and 7z only)"), pw),
      btn(t("Make it"), async () => {
        try {
          const r = await guarded(() => post("archive/create", { paths, dest, name: name.value.trim() || "archive", format: st.format, password: st.format === "tar.gz" ? "" : pw.value }));
          close();
          S.selection.clear();
          S.selecting = false;
          track(r.job, { onDone: () => changed() });
        } catch (e) { fail(e); }
      }, "primary big", "file-zip"),
    ];
  });
}

// ---------- share links (the Share mockup) ----------
const WAYS = {
  anywhere: ["ok", "cloud", "Links open anywhere, through {at}."],
  home: ["warn", "wifi", "Links open only on your home Wi-Fi."],
  integration: ["warn", "info", "Add the Roost File Manager integration in Home Assistant first, or use your own address."],
  update: ["warn", "info", "Update the Roost File Manager integration in HACS and restart Home Assistant first."],
  address: ["warn", "info", "Type your address, for example {x}. That one works only on your home Wi-Fi."],
};
/** Who can open share links now. In Settings also how to reach people elsewhere. */
export function wayNote(way, full) {
  const [kind, ic, text] = WAYS[way.reach] || WAYS.integration;
  if (way.reach === "home") {
    const more = !full ? t("The other person must be connected to it too.")
      : way.via === "ha" ? t("To send them to people elsewhere, switch on remote access in Home Assistant, like Nabu Casa.")
      : t("To send them to people elsewhere, choose Through Home Assistant, or type an address that opens from outside.");
    return h("div", { class: `note ${kind}` }, icon(ic, 18), h("span", null, `${t(text)} ${more}`));
  }
  return h("div", { class: `note ${kind}` }, icon(ic, 18), h("span", { style: { overflowWrap: "anywhere" } }, t(text, { at: way.at?.split("://").pop(), x: "http://192.168.1.50:8100" })));
}

/** One file or folder (a path), or several files under one link: {paths, title}. */
export function shareLink(what) {
  const many = typeof what === "object";
  const name = many ? what.title : nameOf(what);
  if (!S.me.share_links) {
    return toast(S.me.user.admin ? t("Share links are off. Switch them on in Settings.") : t("Share links are off. Ask the admin to switch them on."), { bad: true });
  }
  const st = { hours: 24, pin: true, notify: true, made: null, way: null };
  sheet((close) => {
    const body = h("div", { style: { display: "flex", flexDirection: "column", gap: "16px" } });
    const draw = () => {
      if (st.made) {
        const full = st.made.url.startsWith("/") ? location.origin + st.made.url : st.made.url;
        const copy = () => navigator.clipboard?.writeText(full).then(() => toast(t("Link copied.")), () => toast(full));
        body.replaceChildren(
          h("div", { class: "row-flex", style: { padding: "6px 6px 6px 14px", borderRadius: "14px", border: "1px solid var(--line)", background: "var(--bg)" } },
            h("span", { style: { color: "var(--deep)", display: "flex" } }, icon("link", 18)),
            h("span", { class: "grow", style: { fontFamily: "var(--mono)", fontSize: "13px", overflowWrap: "anywhere" } }, full),
            btn(t("Copy"), copy, "sm", "copy")),
          st.made.pin ? h("div", { class: "note warn" }, icon("key", 18), t("PIN: {pin}. Send it separately; it is shown only now.", { pin: st.made.pin })) : null,
          st.made.reach === "home" ? wayNote(st.made) : null,
          h("div", { class: "note ok" }, icon("lock", 18), t("They see only this, never your other folders.")),
          h("div", { class: "row-flex" },
            navigator.share ? btn(t("Send…"), () => navigator.share({ title: name, url: full }).catch(() => {}), "big flex", "share") : null,
            btn(t("Copy link"), copy, "primary big flex", "link")),
        );
        return;
      }
      if (st.way && !["home", "anywhere"].includes(st.way.reach)) {
        body.replaceChildren(wayNote(st.way), S.me.user.admin ? btn(t("Open Settings"), () => { close(); go("settings"); }, "primary big", "settings") : null);
        return;
      }
      const hours = h("div", { class: "row-flex", style: { gap: "8px" } }, [[1, t("1 hour")], [24, t("1 day")], [168, t("7 days")]].map(([v, l]) => chip(l, st.hours === v, () => { st.hours = v; draw(); }, null, "grow")));
      body.replaceChildren(
        h("div", { style: { display: "flex", flexDirection: "column", gap: "8px" } }, h("div", { style: { fontSize: "14px", fontWeight: 600 } }, t("Link stops working after")), hours),
        setRow(t("Ask for a PIN"), t("4 numbers you send them separately"), toggle(st.pin, t("Ask for a PIN"), (v) => (st.pin = v))),
        setRow(t("Tell me when it is downloaded"), t("A notification in Home Assistant"), toggle(st.notify, t("Tell me when it is downloaded"), (v) => (st.notify = v))),
        st.way?.reach === "home" ? wayNote(st.way) : null,
        h("div", { class: "note ok" }, icon("lock", 18), t("They see only this, never your other folders.")),
        btn(t("Make the link"), async () => {
          try { st.made = await guarded(() => post("shares", { ...(many ? { paths: what.paths, title: what.title } : { path: what }), hours: st.hours, pin: st.pin, notify: st.notify })); draw(); } catch (e) { fail(e); }
        }, "primary big", "link"),
      );
    };
    draw();
    get("shares").then((r) => { st.way = r.way; if (!st.made) draw(); }, () => {});
    return [sheetTitle(t("Share {name}", { name }), t("Anyone with the link can download it")), body];
  });
}

export const setRow = (title, sub, control) =>
  h("div", { class: "setrow" }, h("div", { class: "grow", style: { display: "flex", flexDirection: "column", gap: "2px" } }, h("span", { class: "t" }, title), sub ? h("span", { class: "s" }, sub) : null), control);

// ---------- favourites ----------
export const isFav = (path) => (S.prefs.favourites || []).some((f) => f.path === path);
// Older favourites didn't say whether they are folders; a name without a dot is taken as one.
export const favIsDir = (f) => f.dir ?? !nameOf(f.path).includes(".");
export function toggleFav(path, dir) {
  if (isFav(path)) return removeFav(path);
  const favs = [...(S.prefs.favourites || []), { path, label: nameOf(path) || rootLabel(path), dir: dir ?? undefined }];
  savePrefs({ favourites: favs }).then(changed);
  toast(t("Added to favourites"));
}
/** Takes a favourite away, with Undo putting it back in the same place. */
export function removeFav(path) {
  const before = S.prefs.favourites || [];
  savePrefs({ favourites: before.filter((f) => f.path !== path) }).then(changed);
  toast(t("Removed from favourites"), { action: { label: t("Undo"), run: () => savePrefs({ favourites: before }).then(changed) } });
}
/** Opens a favourite: a folder shows its files, a file opens in its viewer. */
export async function openFav(f) {
  if (favIsDir(f)) return go(`files/${f.path}`);
  try {
    const s = await get("entry", { path: f.path });
    openEntry({ ...s, path: f.path });
  } catch (e) { fail(e); }
}

// ---------- details ----------
/** A photo's camera details as rows: when, which camera, the settings and where (with a map link). */
export function photoRows(p) {
  if (!p) return [];
  const map = p.place ? `https://www.openstreetmap.org/?mlat=${p.place.lat}&mlon=${p.place.lon}#map=16/${p.place.lat}/${p.place.lon}` : null;
  const settings = [p.f ? `f/${p.f}` : "", p.exposure || "", p.iso ? `ISO ${p.iso}` : "", p.focal ? `${p.focal} mm` : ""].filter(Boolean).join(" · ");
  return [
    p.taken ? line(t("Taken"), new Date(p.taken).toLocaleString(document.documentElement.lang, { dateStyle: "medium", timeStyle: "short" })) : null,
    p.camera ? line(t("Camera"), p.camera) : null,
    settings ? line(t("Settings"), h("bdi", null, settings)) : null,
    map ? line(t("Place"), h("a", { href: map, target: "_blank", rel: "noopener noreferrer" }, t("Show on map"))) : null,
  ].filter(Boolean);
}

export async function details(path) {
  try {
    const s = await get("entry", { path });
    const photo = s.kind === "image" && !s.protected ? (await get("image/info", { path }).catch(() => null))?.photo : null;
    sheet(() => [
      h("div", { class: "row-flex" }, tile(s.kind, 52, 26), h("div", { class: "grow" }, h("h1", { style: { fontSize: "20px", overflowWrap: "anywhere" } }, s.name), h("div", { class: "muted", style: { fontSize: "14px" } }, prettyPath(parentOf(path))))),
      h("div", { class: "card", style: { gap: "8px", fontSize: "14px" } },
        line(t("Size"), bytes(s.size) + (s.files != null ? ` · ${t("{n} files", { n: s.files })}` : "")),
        line(t("Changed"), new Date(s.modified * 1000).toLocaleString(document.documentElement.lang)),
        s.protected ? line(t("Protected"), s.unlocked ? t("Open for now") : t("Locked")) : null,
        s.link ? line(t("Link"), t("This is a shortcut to another place")) : null),
      photo ? h("div", { class: "card", style: { gap: "8px", fontSize: "14px" } }, photoRows(photo)) : null,
    ]);
  } catch (e) { fail(e); }
}
const line = (a, b) => h("div", { class: "row-flex" }, h("span", { class: "muted grow" }, a), h("span", { style: { fontWeight: 600, textAlign: "end" } }, b));

export function prettyPath(p) {
  if (!p) return "";
  // A file opened from an archive, backup or server: its private folder names mean nothing to people.
  if (isPeek(p)) return [t("Preview"), ...p.split("/").slice(3)].join(isRtl() ? " ‹ " : " › ");
  const [root, ...rest] = p.split("/");
  return [rootLabel(root), ...rest].join(isRtl() ? " ‹ " : " › ");
}

/** The "…" menu of one file or folder. */
/** Everything that can be done with one file or folder, without what is already on the screen (skip). */
function moreItems(e, dir, { skip = [], extra = null } = {}) {
  const p = e.path;
  return [
    ...(extra || []),
    [t("Open"), e.dir ? "folder" : "eye", () => openEntry(e)],
    !e.dir && [t("Download"), "download", () => download(p)],
    e.dir && [t("Download as ZIP"), "download", () => download(p)],
    canEdit(p) && [t("Rename"), "pencil", () => renameOne(p)],
    [t("Copy"), "copy", () => copyPaths([p], "copy")],
    canEdit(p) && [t("Move"), "move", () => copyPaths([p], "move")],
    canUpload(dir) && [t("Make an archive"), "file-zip", () => makeArchive([p], dir)],
    // Only where Open shows it another way (a table, a finished page); otherwise Open is the editor already.
    e.editable && !e.dir && viewerOf(e) && [t("Edit"), "file-code", () => go(`edit/${p}`)],
    canEdit(p) && p.includes("/") && S.me.share_links && [t("Share link"), "share", () => shareLink(p)],
    S.me.user.admin && [t("Send to a server"), "network-drive", () => sendToServer([p])],
    canUpload(parentOf(p)) && !e.protected && [t("Lock with a password"), "lock", () => lockWithPassword([p], parentOf(p))],
    canEdit(p) && [isHidden(p) ? t("Show it again") : t("Hide"), isHidden(p) ? "eye" : "eye-off", () => hidePaths([p], !isHidden(p))],
    parentOf(p) && parentOf(p) !== dir && [t("Open its folder"), "folder", () => go(`files/${parentOf(p)}`)],
    [isFav(p) ? t("Remove from favourites") : t("Add to favourites"), "star", () => toggleFav(p, !!e.dir)],
    e.kind === "image" && !e.dir && !isPeek(p) && [t("Add to album"), "image-add", () => import("./albums.js").then((m) => m.albumSheet([p]))],
    [t("Tags"), "palette", () => import("./tags.js").then((m) => m.tagSheet([p]))],
    [t("Details"), "info", () => details(p)],
    canEdit(p) && [t("Delete"), "bin", () => deletePaths([p]), "danger"],
  ].filter(Boolean).filter(([label]) => !skip.includes(label));
}
export function moreSheet(e, dir, opts) {
  const p = e.path, items = moreItems(e, dir, opts);
  sheet((close) => [
    h("div", { class: "row-flex" }, tile(e.kind, 44), h("div", { class: "grow" }, h("span", { class: "cut", "data-name": e.name, style: { fontWeight: 600, fontSize: "16px" } }, e.name), h("div", { class: "muted", style: { fontSize: "13px" } }, e.dir ? t("{n} items", { n: e.items ?? 0 }) : `${bytes(e.size)} · ${when(e.modified)}`))),
    h("div", { style: { display: "flex", flexDirection: "column" } }, items.map(([label, ic, fn, cls]) =>
      h("button", { class: "frow", style: { paddingInline: "4px", color: cls === "danger" ? "var(--bad-fg)" : "" }, onclick: () => { close(); fn(); } }, icon(ic, 22), h("span", { style: { fontSize: "15px", fontWeight: 500 } }, label)))),
  ]);
}

// ---------- the "New" menu ----------
/** Everything you can make in a folder, in one place: upload, a folder, a file, or a server connection. */
export function newMenu(dir, { withUpload = false } = {}) {
  const items = [
    withUpload && canUpload(dir) && [t("Upload files"), t("From this phone or computer"), "upload", () => import("./upload.js").then((m) => m.uploadSheet(dir))],
    canUpload(dir) && [t("New folder"), t("An empty folder here"), "folder-add", () => newFolder(dir)],
    canUpload(dir) && [t("New file"), t("An empty file to write in, like notes or settings"), "file", () => newFile(dir)],
    canUpload(dir) && [t("Save from a link"), t("A file from a web address"), "link", () => saveFromLink(dir)],
    S.me.user.admin && [t("Connect a server"), t("Another computer or storage box on your network"), "network-drive", () => go("network/new")],
  ].filter(Boolean);
  sheet((close) => [
    sheetTitle(t("New")),
    h("div", { style: { display: "flex", flexDirection: "column" } }, items.map(([label, sub, ic, fn]) =>
      h("button", { class: "frow", style: { paddingInline: "4px" }, onclick: () => { close(); fn(); } }, tile("folder", 44, 22, ic),
        h("div", { class: "grow", style: { display: "flex", flexDirection: "column", gap: "2px" } }, h("span", { style: { fontSize: "15px", fontWeight: 600 } }, label), h("span", { class: "muted", style: { fontSize: "13px" } }, sub))))),
  ]);
}

/** Paste a web address and the file goes straight into the folder, without passing through this phone or computer. */
export function saveFromLink(dir) {
  sheet((close) => {
    const input = h("input", { type: "url", inputmode: "url", dir: "ltr", placeholder: "https://", autocomplete: "off", autocapitalize: "off", spellcheck: "false", maxlength: "4000", "aria-label": t("Link") });
    const note = h("div");
    const ok = async () => {
      const link = input.value.trim();
      if (!link) return input.focus();
      note.replaceChildren();
      try {
        const r = await post("fetch", { url: link, dest: dir });
        close();
        track(r.job, { doneMsg: t("Saved in {name}.", { name: prettyPath(dir).split(/ [›‹] /).pop() }) });
      } catch (e) { note.replaceChildren(h("div", { class: "note bad" }, icon("warning", 18), errMsg(e))); }
    };
    input.addEventListener("keydown", (e) => e.key === "Enter" && ok());
    return [sheetTitle(t("Save from a link"), t("Saving in {where}", { where: prettyPath(dir) })), h("label", { class: "field" }, t("Link"), input), note, btn(t("Save"), ok, "primary big", "download")];
  });
}

// ---------- hide and show ----------
/** Hide files the usual way: a dot at the start of the name. Showing them takes the dot away again. */
export async function hidePaths(paths, hide = true) {
  let done = 0;
  for (const p of paths) {
    const old = nameOf(p);
    const name = hide ? "." + old : old.replace(/^\.+/, "");
    if (!name || name === old) continue;
    try { await guarded(() => post("rename", { path: p, name })); done++; } catch (e) { fail(e); }
  }
  S.selection.clear();
  S.selecting = false;
  await afterMove();
  if (!done) return;
  toast(hide ? t("Hidden. Turn on Show hidden files in View to see it again.") : t("It shows again."), hide ? {
    ms: 8000,
    action: { label: t("Undo"), run: () => hidePaths(paths.map((p) => `${parentOf(p)}/.${nameOf(p)}`), false) },
  } : {});
}
export const isHidden = (p) => nameOf(p).startsWith(".");

// ---------- lock with a password ----------
/** Put files in a locked 7z archive (AES-256). The originals can go to the bin once it is made. */
export function lockWithPassword(paths, dest) {
  const st = { binIt: false };
  sheet((close) => {
    const name = h("input", { value: paths.length === 1 ? nameOf(paths[0]).replace(/^\./, "").replace(/\.[^.]+$/, "") : t("Locked files"), "aria-label": t("Name") });
    const pw = h("input", { type: "password", autocomplete: "new-password", "aria-label": t("Password") });
    const pw2 = h("input", { type: "password", autocomplete: "new-password", "aria-label": t("Type it again") });
    return [
      sheetTitle(t("Lock with a password"), t("Only someone with the password can open it.")),
      h("label", { class: "field" }, t("Name"), name),
      h("label", { class: "field" }, t("Password"), pw),
      h("label", { class: "field" }, t("Type it again"), pw2),
      h("div", { class: "note warn" }, icon("warning", 18), t("Keep the password safe: nobody can open the file without it, not even an admin.")),
      canEdit(paths[0]) ? h("div", { class: "setrow" }, h("div", { class: "grow t" }, t("Move the originals to the bin when it's done")), toggle(st.binIt, t("Move the originals to the bin when it's done"), (v) => (st.binIt = v))) : null,
      btn(t("Lock it"), async () => {
        if (pw.value.length < 6) return toast(t("Use at least 6 letters or numbers for the password."), { bad: true });
        if (pw.value !== pw2.value) return toast(t("The two passwords are not the same."), { bad: true });
        try {
          const r = await guarded(() => post("archive/create", { paths, dest, name: name.value.trim() || "locked", format: "7z", password: pw.value }));
          if (!r) return;
          close();
          S.selection.clear();
          S.selecting = false;
          track(r.job, { onDone: () => { if (st.binIt) post("delete", { paths }).then(changed).catch(fail); else changed(); } });
        } catch (e) { fail(e); }
      }, "primary big", "lock"),
    ];
  });
}

// ---------- send to a server ----------
/** Copy files to a NAS or computer you've connected in Network. */
export async function sendToServer(paths) {
  let places;
  try { places = (await get("net")).places; } catch (e) { return fail(e); }
  if (!places.length) {
    return toast(t("Connect a server first in Network."), { action: { label: t("Network"), run: () => go("network/new") } });
  }
  const send = (id) => import("./screens/network.js").then((m) => m.pickRemoteFolder(id, async (dest) => {
    try {
      const r = await post(`net/${id}/put`, { sources: paths, dest });
      S.selection.clear();
      S.selecting = false;
      changed();
      track(r.job);
    } catch (e) { fail(e); }
  }));
  if (places.length === 1) return send(places[0].id);
  sheet((close) => [
    sheetTitle(t("Send to which server?"), t("{n} items", { n: paths.length })),
    h("div", { style: { display: "flex", flexDirection: "column" } }, places.map((p) =>
      h("button", { class: "frow", style: { paddingInline: "4px" }, onclick: () => { close(); send(p.id); } }, tile("nas"),
        h("div", { class: "grow", style: { display: "flex", flexDirection: "column", gap: "2px" } }, h("span", { style: { fontWeight: 600 } }, p.name || p.host), h("span", { class: "muted", style: { fontSize: "13px" } }, `${p.kind.toUpperCase()} · ${p.host}`))))),
  ]);
}
