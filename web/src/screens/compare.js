// A backup next to how things are now: what changed, what is missing and what is new, and bringing one file back.
import { post, get } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, ibtn, btn, chip, tile, bytes, when, ask, toast, nameText } from "../ui.js";
import { S, canEdit, changed } from "../state.js";
import { go } from "../main.js";
import { guarded, fail, openEntry, prettyPath } from "../actions.js";
import { track } from "../jobs.js";

const PART = { homeassistant: "config", share: "share", media: "media", ssl: "ssl", addons: "addons", addons_local: "addons" };
const rootOf = (part) => PART[part.replace(/\.tar(\.gz)?$/, "")];
/** Only a part whose folder is one of your places can be compared (apps keep theirs to themselves). */
export const canCompare = (part) => { const id = rootOf(part); return !!id && S.me.roots.some((r) => r.id === id); };

const hiddenName = (n) => n.split("/").some((p) => p.startsWith("."));
const LISTS = [["changed", "Different"], ["gone", "Missing now"], ["added", "New since"]];
const SHOW = 300;

/** Fetch the backup's copy of a file into the private preview area; resolves to its path. */
function copyOf(c, row) {
  return guarded(() => post("peek", { path: c.entry.path, part: c.st.part, password: c.st.password, entry: row.entry }))
    .then((r) => r && new Promise((ok, no) => track(r.job, { quick: true, quiet: true, onDone: (x) => ok(x.path), onStop: () => no(null) })));
}

/** Put the backup's copy back in its place. The file that is there now goes to the bin. */
export async function bringBack(c, row) {
  const root = c.st.cmp.root;
  const now = row.now != null;
  const a = await ask(t("Bring back {name}?", { name: row.name.split("/").pop() }), now ? (S.me.bin_enabled ? t("The file you have now goes to the bin, so you can undo this.") : t("The file you have now is replaced. The bin is off, so this can't be undone.")) : t("It goes back to {where}.", { where: prettyPath(`${root}/${row.name}`.replace(/\/[^/]+$/, "")) }),
    [{ label: t("Bring it back"), value: true, cls: "primary" }, { label: t("Cancel"), value: false }]);
  if (!a) return false;
  const r = await guarded(() => post("backup/restore", { path: c.entry.path, part: c.st.part, password: c.st.password, entry: row.entry }));
  if (!r) return false;
  return new Promise((done) => track(r.job, { quick: true, quiet: true, onStop: () => done(false), onDone: () => {
    // It is the same as in the backup now.
    for (const k of ["changed", "gone"]) c.st.cmp[k] = c.st.cmp[k].filter((x) => x.name !== row.name);
    c.st.cmp.same++;
    toast(t("{name} is back.", { name: row.name.split("/").pop() }));
    changed();
    done(true);
  } }));
}

export function backupCompare(box, c) {
  const { st, back, onClose } = c;
  const view = (st.cmpView ||= { list: "changed", hidden: false, all: false });
  const head = h("div", { class: "row-flex", style: { gap: "12px" } }, ibtn(t("Back"), "arrow-left", back, { class: "bare" }), tile("folder", 48, 24, "compare"),
    h("div", { class: "grow", style: { minWidth: 0 } }, h("h2", null, t("Compared with now")), h("div", { class: "muted", style: { fontSize: "13px" } }, st.backup?.date ? new Date(st.backup.date).toLocaleString(document.documentElement.lang, { dateStyle: "medium", timeStyle: "short" }) : c.entry.name)),
    onClose ? ibtn(t("Close"), "close", onClose, { class: "bare" }) : null);

  if (!st.cmp) {
    box.replaceChildren(head, h("div", { class: "empty" }, t("Comparing every file…")));
    if (st.comparing) return;
    st.comparing = true;
    guarded(() => post("backup/compare", { path: c.entry.path, part: st.part, password: st.password }))
      .then((r) => { if (!r) { st.comparing = false; return back(); } track(r.job, { quick: true, quiet: true, onStop: () => { st.comparing = false; back(); }, onDone: (d) => { st.comparing = false; st.cmp = d; const first = LISTS.find(([k]) => shown(k).length); if (first) view.list = first[0]; if (box.isConnected) backupCompare(box, c); } }); })
      .catch((e) => { st.comparing = false; fail(e); back(); });
    return;
  }

  function shown(k) { return st.cmp[k].filter((x) => view.hidden || S.prefs.show_hidden || !hiddenName(x.name)); }
  const redraw = () => backupCompare(box, c);
  const rows = shown(view.list);
  const total = LISTS.reduce((n, [k]) => n + shown(k).length, 0);
  const hiddenLeft = view.hidden || S.prefs.show_hidden ? 0 : LISTS.reduce((n, [k]) => n + st.cmp[k].filter((x) => hiddenName(x.name)).length, 0);
  const mayEdit = canEdit(st.cmp.root);

  const openRow = async (row) => {
    const now = `${st.cmp.root}/${row.name}`;
    try {
      if (view.list === "added") return openEntry({ ...(await get("entry", { path: now })), path: now });
      const old = await copyOf(c, row);
      if (!old) return;
      const e = await get("entry", { path: old });
      if (view.list === "changed" && e.editable) {
        S.comparing = { old, now, back: mayEdit ? () => bringBack(c, row) : null };
        return go(`diff/${encodeURIComponent(old)}%0A${encodeURIComponent(now)}`);
      }
      openEntry({ ...e, path: old });
    } catch (e) { if (e) fail(e); }
  };

  box.replaceChildren(head,
    total ? h("div", { class: "row-flex wrap", style: { gap: "8px" } }, LISTS.map(([k, l]) => chip(`${t(l)} (${shown(k).length})`, view.list === k, () => { view.list = k; view.all = false; redraw(); }, null, "sm")))
      : h("div", { class: "note ok" }, icon("check", 18), t("Nothing is different.")),
    total ? h("div", { class: "inside", style: { display: "flex", flexDirection: "column", gap: "2px" } },
      rows.length ? rows.slice(0, view.all ? Infinity : SHOW).map((row) => h("div", { class: "arow" },
        h("button", { class: "aopen", onclick: () => openRow(row) },
          h("span", { class: "grow", style: { minWidth: 0 } }, h("bdi", { class: "aname", style: { display: "block" } }, nameText(row.name)),
            h("span", { class: "muted", style: { fontSize: "12px" } }, view.list === "gone" ? bytes(row.size) : `${bytes(row.now)} · ${when(row.modified)}`)), icon("chevron-right", 18, 0)),
        view.list !== "added" && mayEdit ? ibtn(t("Bring back {name}?", { name: row.name }).replace(/[?？؟¿]/g, ""), "history", () => bringBack(c, row).catch(fail)) : null)) : h("div", { class: "muted", style: { padding: "14px" } }, t("None.")),
      rows.length > SHOW && !view.all ? btn(t("Show all {n}", { n: rows.length }), () => { view.all = true; redraw(); }) : null) : null,
    st.cmp.more ? h("div", { class: "muted", style: { fontSize: "13px" } }, t("Only the first 5,000 of each are listed.")) : null,
    hiddenLeft ? btn(t("Show {n} hidden files that differ too", { n: hiddenLeft }), () => { view.hidden = true; redraw(); }, "sm", "eye") : null,
    h("div", { class: "muted", style: { fontSize: "13px" } }, t("{n} files are the same. The database and logs are left out.", { n: st.cmp.same })));
}
