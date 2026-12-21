// Rules that run on their own: keep a folder tidy, or send new files to a server.
import { get, post, del } from "../api.js";
import { t, tResult } from "../i18n.js";
import { h, icon, ibtn, chip, btn, toggle, tile, bytes, ago, toast, ask, swap } from "../ui.js";
import { tabbar, go } from "../main.js";
import { fail, setRow, prettyPath } from "../actions.js";
import { track } from "../jobs.js";
import { pickLocalFolder, pickRemoteFolder } from "./network.js";
import { pageMenu } from "../help.js";

const EVERY = [[1, "Every hour"], [6, "Every 6 hours"], [24, "Every day"], [168, "Every week"]];

/** One line that says what a rule does, in plain words. */
export function describeRule(r, places) {
  const where = prettyPath(r.folder);
  const often = t(EVERY.find((e) => e[0] === r.every_hours)?.[1] || "Every day");
  if (r.kind === "copy") {
    const p = places.find((x) => x.id === r.place);
    return t("Sends new files from {where} to {server} · {often}", { where, server: p?.name || p?.host || t("Server"), often });
  }
  const parts = [];
  if (r.older_than_days) parts.push(t("removes files older than {n} days", { n: r.older_than_days }));
  if (r.keep_newest) parts.push(t("keeps only the newest {n}", { n: r.keep_newest }));
  return t("In {where}: {what} · {often}", { where, what: parts.join(t(" and ")), often });
}

export function rulesScreen(tail) {
  if (tail === "new" || tail?.startsWith("edit/")) return ruleForm(tail === "new" ? null : tail.slice(5));
  const root = h("div", { class: "screen" });
  let data = null;
  const draw = () => {
    swap(root,
      h("div", { class: "pad" }, h("div", { class: "row-flex head" }, ibtn(t("Back"), "arrow-left", () => go("settings"), { class: "bare" }),
        h("div", { class: "grow" }, h("h1", { class: "title small" }, t("Rules"))),
        btn(t("New rule"), () => go("rules/new"), "primary", "plus"), pageMenu("rules"))),
      h("div", { class: "scroll", style: { padding: "14px 20px 110px", display: "flex", flexDirection: "column", gap: "14px" } },
        !data ? h("div", { class: "empty" }, t("Opening…"))
          : data.rules.length ? data.rules.map((r) => h("section", { class: "card", style: { padding: "14px", gap: "10px" } },
            h("div", { class: "row-flex", style: { gap: "12px" } },
              tile(r.kind === "copy" ? "nas" : "zip", 44, 22, r.kind === "copy" ? "server" : "bin"),
              h("div", { class: "grow" }, h("div", { style: { fontSize: "15px", fontWeight: 600 } }, r.name), h("div", { class: "muted", style: { fontSize: "13px" } }, describeRule(r, data.places))),
              toggle(r.enabled, r.name, (v) => post("rules", { ...r, enabled: v }).then(load).catch(fail))),
            h("div", { class: "row-flex wrap", style: { gap: "8px" } },
              h("span", { class: "muted grow", style: { fontSize: "12px" } }, r.last_run ? `${t("Last run")}: ${ago(r.last_run)} · ${tResult(r.last_result)}` : t("Not run yet")),
              btn(t("Run now"), () => post(`rules/${r.id}/run`).then((x) => track(x.job, { onDone: load })).catch(fail), "sm", "play"),
              btn(t("Change"), () => go(`rules/edit/${r.id}`), "sm", "pencil"))))
          : h("div", { class: "empty" }, h("div", { class: "big" }, icon("history", 48, 0.3)),
            t("No rules yet. A rule can remove old camera pictures every day, or send new backups to your NAS."))),
      tabbar("settings"));
  };
  const load = () => Promise.all([get("rules"), get("net").catch(() => ({ places: [] }))]).then(([r, n]) => { data = { rules: r.rules, places: n.places }; draw(); }).catch(fail);
  draw();
  load();
  return { el: root };
}

function ruleForm(id) {
  const root = h("div", { class: "screen" });
  const st = { id: "", name: "", kind: "clean", enabled: true, folder: "", inside_folders: false, older_than_days: 30, keep_newest: null, place: "", remote_folder: "", every_hours: 24 };
  let places = [];
  const preview = h("div");
  const draw = () => {
    const num = (key, label, min, max) => {
      const on = st[key] != null;
      const i = h("input", { type: "number", min, max, value: st[key] ?? "", class: "num", "aria-label": label });
      i.onchange = () => { st[key] = Math.max(min, Math.min(max, +i.value || min)); showPreview(); };
      return h("div", { class: "row-flex", style: { gap: "10px" } },
        toggle(on, label, (v) => { st[key] = v ? (key === "older_than_days" ? 30 : 50) : null; draw(); showPreview(); }),
        h("span", { class: "grow", style: { fontSize: "15px" } }, label), on ? i : null);
    };
    const folderRow = h("button", { class: "frow", style: { paddingInline: 0, width: "100%", border: 0, background: "none", textAlign: "start" }, onclick: () => pickLocalFolder((p) => { st.folder = p; draw(); showPreview(); }, st.folder || undefined) },
      tile("folder"), h("div", { class: "grow" }, h("div", { class: "name" }, st.folder ? prettyPath(st.folder) : t("Choose a folder")), h("div", { class: "meta" }, t("The folder it looks at"))), icon("chevron-right", 20, 0));
    const placeSel = h("select", { "aria-label": t("Server"), style: { height: "44px", borderRadius: "12px", border: "1px solid var(--line)", background: "var(--card)", padding: "0 12px", fontSize: "15px", flex: 1 } },
      h("option", { value: "" }, t("Choose a server")), places.map((p) => h("option", { value: p.id }, p.name || p.host)));
    placeSel.value = st.place;
    placeSel.onchange = () => { st.place = placeSel.value; st.remote_folder = ""; draw(); };
    const name = h("input", { value: st.name, placeholder: t("Camera pictures"), maxlength: 80 });
    name.oninput = () => (st.name = name.value);
    swap(root,
      h("div", { class: "pad" }, h("div", { class: "row-flex head" }, ibtn(t("Back"), "arrow-left", () => go("rules"), { class: "bare" }),
        h("div", { class: "grow" }, h("h1", { class: "title small" }, id ? t("Change rule") : t("New rule"))), pageMenu("rules"))),
      h("div", { class: "scroll", style: { padding: "14px 20px 40px", display: "flex", flexDirection: "column", gap: "12px", maxWidth: "560px", width: "100%", marginInline: "auto" } },
        h("label", { class: "field" }, t("Name"), name),
        h("div", { class: "row-flex", style: { gap: "6px" } },
          chip(t("Tidy a folder"), st.kind === "clean", () => { st.kind = "clean"; draw(); showPreview(); }, "bin", "grow sm"),
          chip(t("Send to a server"), st.kind === "copy", () => { st.kind = "copy"; draw(); }, "server", "grow sm")),
        h("section", { class: "card", style: { padding: "6px 14px" } }, folderRow),
        setRow(t("Also inside its folders"), null, toggle(st.inside_folders, t("Also inside its folders"), (v) => { st.inside_folders = v; showPreview(); })),
        st.kind === "clean" ? h("section", { class: "card", style: { gap: "12px" } },
          num("older_than_days", t("Remove files older than (days)"), 1, 3650),
          num("keep_newest", t("Keep only the newest files"), 1, 100000),
          h("div", { class: "muted", style: { fontSize: "12px" } }, t("Removed files go to the recycle bin first. Protected files and hidden files are never touched.")),
          preview) : null,
        st.kind === "copy" ? h("section", { class: "card", style: { gap: "12px" } },
          places.length ? h("div", { class: "row-flex" }, placeSel) : h("div", { class: "note warn" }, icon("info", 18), t("Connect a server in Network first.")),
          st.place ? h("button", { class: "frow", style: { paddingInline: 0, width: "100%", border: 0, background: "none", textAlign: "start" }, onclick: () => pickRemoteFolder(st.place, (p) => { st.remote_folder = p; draw(); }) },
            tile("nas"), h("div", { class: "grow" }, h("div", { class: "name" }, "/" + st.remote_folder), h("div", { class: "meta" }, t("The folder on the server"))), icon("chevron-right", 20, 0)) : null,
          h("div", { class: "muted", style: { fontSize: "12px" } }, t("Each time, only files that are new or changed since the last run are sent. Protected files never leave the house."))) : null,
        h("div", null, h("div", { style: { fontWeight: 600, fontSize: "15px", marginBottom: "6px" } }, t("How often")),
          h("div", { class: "row-flex wrap", style: { gap: "6px" } }, EVERY.map(([v, l]) => chip(t(l), st.every_hours === v, () => { st.every_hours = v; draw(); }, null, "sm")))),
        setRow(t("On"), t("Runs by itself when on"), toggle(st.enabled, t("On"), (v) => (st.enabled = v))),
        btn(t("Save"), save, "primary big", "save"),
        id ? btn(t("Remove this rule"), remove, "danger") : null));
  };
  async function showPreview() {
    if (st.kind !== "clean" || !st.folder || (st.older_than_days == null && st.keep_newest == null)) return preview.replaceChildren();
    preview.replaceChildren(h("div", { class: "muted" }, t("Looking…")));
    try {
      const r = await post("rules/preview", st);
      preview.replaceChildren(h("div", { class: r.files ? "note warn" : "note ok" }, icon(r.files ? "info" : "check", 18),
        r.files ? t("Right now it would remove {n} files ({size}).", { n: r.files, size: bytes(r.size) }) : t("Right now there is nothing to remove.")));
    } catch (e) { preview.replaceChildren(h("div", { class: "note bad" }, t(e.message))); }
  }
  async function save() {
    try {
      if (!st.name.trim()) st.name = st.folder.split("/").pop() || t("Rule");
      await post("rules", st);
      toast(t("Saved."));
      go("rules");
    } catch (e) { fail(e); }
  }
  async function remove() {
    if (!(await ask(t("Remove {name}?", { name: st.name }), t("Files are not touched."), [{ label: t("Remove"), value: true, cls: "danger" }, { label: t("Cancel"), value: false }]))) return;
    await del(`rules/${id}`).catch(fail);
    go("rules");
  }
  Promise.all([get("net").catch(() => ({ places: [] })), id ? get("rules") : null]).then(([n, r]) => {
    places = n.places;
    if (r) Object.assign(st, r.rules.find((x) => x.id === id) || {});
    draw();
    showPreview();
  }).catch(fail);
  draw();
  return { el: root };
}
