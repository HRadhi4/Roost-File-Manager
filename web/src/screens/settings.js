// Settings (the Settings mockup): look and language for everyone; people, folders and safety for admins.
import { get, post } from "../api.js";
import { t, LANG_NAMES, getLang } from "../i18n.js";
import { ftpCard } from "./ftp.js";
import { h, icon, ibtn, chip, btn, toggle, tile, sheet, sheetTitle, toast, ago, ask, swap } from "../ui.js";
import { S, changed } from "../state.js";
import { tabbar, savePrefs, isTablet, go, backBtn } from "../main.js";
import { pageMenu, networkFolderGuide } from "../help.js";
import { fail, setRow, prettyPath, wayNote } from "../actions.js";
import { pickLocalFolder } from "./network.js";

const LEVELS = [["none", "No access"], ["view", "Look only"], ["upload", "Look and upload"], ["edit", "Everything"]];
const ROOT_KIND = { config: "lock", media: "image", share: "folder", backups: "zip", apps: "code", ssl: "lock" };
const ROOT_NOTE = { config: "Passwords and keys stay locked", media: "Pictures, videos and sounds", share: "Shared with other apps", backups: "Home Assistant backups", apps: "Other apps' settings", ssl: "Certificates (look only)" };

// The last settings, shown straight away on the next visit (no half page that jumps when the rest arrives).
let lastAdmin = null;

export function settingsScreen() {
  const root = h("div", { class: "screen" });
  let adminData = lastAdmin ? structuredClone(lastAdmin) : null;
  const admin = S.me.user.admin;

  async function save(patch) {
    try {
      adminData.settings = { ...adminData.settings, ...patch };
      await post("settings", adminData.settings);
      lastAdmin = structuredClone(adminData);
      const me = await get("me");
      Object.assign(S.me, me);
    } catch (e) { fail(e); }
  }

  const themeOpt = (value, label, a, b) =>
    h("button", { class: `theme-opt ${S.prefs.theme === value ? "on" : ""}`, "aria-pressed": S.prefs.theme === value ? "true" : "false", onclick: () => { savePrefs({ theme: value }); draw(); } },
      h("div", { class: "pv", "aria-hidden": "true", style: { background: a } }, h("div", { style: { height: "6px", width: "60%", borderRadius: "3px", background: b } }), h("div", { style: { height: "14px", borderRadius: "4px", background: b, opacity: 0.35 } })),
      label);

  function look() {
    const lang = h("select", { "aria-label": t("Language"), style: { height: "44px", minWidth: "180px", borderRadius: "12px", border: "1px solid var(--line)", background: "var(--card)", padding: "0 12px", fontSize: "15px" } },
      LANG_NAMES.map(([v, name]) => h("option", { value: v }, name)));
    lang.value = S.prefs.lang || getLang();
    lang.onchange = () => savePrefs({ lang: lang.value }).then(changed);
    return h("section", { class: "card" }, h("h2", { class: "sub" }, t("Look")),
      h("div", { class: "even-row" },
        themeOpt("light", t("Light"), "#F6F3EC", "#1E1C18"), themeOpt("dark", t("Dark"), "#151412", "#F3EEE4"), themeOpt("system", t("System"), "linear-gradient(90deg,#F6F3EC 50%,#151412 50%)", "#C27A12")),
      h("div", { class: "muted", style: { fontSize: "13px" } }, t("System follows your phone or computer, day and night.")),
      h("div", { class: "row-flex", style: { gap: "12px" } }, h("span", { class: "grow", style: { fontSize: "15px", fontWeight: 600 } }, t("Language")), lang));
  }

  function people() {
    const users = adminData.users.filter((u) => u.active);
    const acc = adminData.settings.access || {};
    const describe = (u) => {
      if (u.admin) return t("Everything (admin)");
      const r = acc[u.id]?.roots || {};
      const parts = Object.entries(r).filter(([, l]) => l !== "none").map(([id, l]) => `${adminData.roots.find((x) => x.id === id)?.label || id}: ${t(LEVELS.find((x) => x[0] === l)[1])}`);
      return parts.length ? parts.join(", ") : t("No access");
    };
    const COLORS = [["#FBEBCB", "#8A5A0B"], ["#DCE8F7", "#2F6DB5"], ["#D8EEEA", "#1F7A6E"], ["#EEE2F6", "#8A4FB0"], ["#F4E0EC", "#A0457A"]];
    return h("section", { class: "card" }, h("h2", { class: "sub" }, t("Who can use it")),
      users.map((u, i) => h("div", { class: "row-flex", style: { gap: "12px" } },
        h("div", { class: "avatar", style: { background: COLORS[i % 5][0], color: COLORS[i % 5][1] } }, (u.name || "?").slice(0, 2).toUpperCase()),
        h("div", { class: "grow" }, h("div", { style: { fontSize: "15px", fontWeight: 600 } }, u.name + (u.id === adminData.me ? ` (${t("you")})` : "")), h("div", { class: "muted", style: { fontSize: "13px" } }, describe(u))),
        u.admin ? null : btn(t("Change"), () => editPerson(u), "sm"))),
      h("div", { class: "muted", style: { fontSize: "12px" } }, t("Admins always have full access. People who aren't admins never see protected files.")));
  }

  function editPerson(u) {
    const acc = structuredClone(adminData.settings.access || {});
    acc[u.id] = acc[u.id] || { roots: {} };
    sheet((close) => [
      sheetTitle(u.name, t("What can they do in each place?")),
      adminData.roots.map((r) => {
        const row = h("div", { class: "row-flex wrap", style: { gap: "6px" } });
        const draw = () => row.replaceChildren(...LEVELS.filter(([v]) => (r.id === "config" ? v === "none" || v === "view" : true) && (!r.writable ? v === "none" || v === "view" : true))
          .map(([v, l]) => chip(t(l), (acc[u.id].roots[r.id] || "none") === v, () => { acc[u.id].roots[r.id] = v; draw(); }, null, "sm")));
        draw();
        return h("div", { style: { display: "flex", flexDirection: "column", gap: "6px" } }, h("div", { style: { fontWeight: 600, fontSize: "14px" } }, t(r.label)), row);
      }),
      btn(t("Save"), async () => { await save({ access: acc }); close(); draw(); toast(t("Saved.")); }, "primary big"),
    ]);
  }

  function folders() {
    const s = adminData.settings;
    return h("section", { class: "card" }, h("h2", { class: "sub" }, t("Folders it can reach")),
      adminData.roots.map((r) => h("div", { class: "row-flex", style: { gap: "12px" } }, tile(ROOT_KIND[r.id] || "folder", 40, 20),
        h("div", { class: "grow" }, h("div", { style: { fontSize: "15px", fontWeight: 600 } }, t(r.label)), h("div", { class: "muted", style: { fontSize: "13px" } }, t(ROOT_NOTE[r.id] || (r.writable ? "Read and write" : "Look only")))),
        toggle(s.roots_enabled?.[r.id] !== false, r.label, (v) => save({ roots_enabled: { ...(s.roots_enabled || {}), [r.id]: v } })))),
      S.me.mode === "app" ? h("div", { class: "muted", style: { fontSize: "12px" } }, t("As a Home Assistant App it can only reach these folders, never the whole computer. NAS shares added in Settings › System › Storage appear inside Media or Share.")) : null);
  }

  function safety() {
    const s = adminData.settings;
    const days = h("select", { "aria-label": t("Days in the bin"), style: { height: "40px", borderRadius: "12px", border: "1px solid var(--line)", background: "var(--card)", padding: "0 10px", fontSize: "14px" } },
      [7, 14, 30, 60, 90].map((d) => h("option", { value: d }, t("{n} days", { n: d }))));
    days.value = s.bin_days;
    days.onchange = () => save({ bin_days: +days.value });
    return h("section", { class: "card" }, h("h2", { class: "sub" }, t("Safety")),
      setRow(t("Recycle bin"), t("Keeps deleted files for a while"), toggle(s.bin_enabled, t("Recycle bin"), (v) => save({ bin_enabled: v }))),
      s.bin_enabled ? setRow(t("How long"), null, days) : null,
      setRow(t("Ask before replacing"), t("When a file with the same name exists"), toggle(s.ask_replace, t("Ask before replacing"), (v) => save({ ask_replace: v }))),
      setRow(t("Copy before saving code"), t("So you can always go back"), toggle(s.copy_before_save, t("Copy before saving code"), (v) => save({ copy_before_save: v }))),
      h("a", { href: "#", style: { fontSize: "14px", fontWeight: 600, textDecoration: "none" }, onclick: (e) => { e.preventDefault(); activity(); } }, t("See the activity log")));
  }

  let ftpBox = null;

  let way = null; // where new links open now: {via, reach, at}
  const askWay = () => get("shares").then((r) => { const was = JSON.stringify(way); way = r.way; if (JSON.stringify(way) !== was) draw(); }, () => {});

  function shares() {
    const s = adminData.settings;
    if (s.share_links && !way) askWay();
    const via = s.share_through || way?.via || (s.share_address ? "own" : "ha");
    const choose = (v) => save({ share_through: v }).then(askWay).then(draw);
    const addr = h("input", { value: s.share_address || "", placeholder: "https://files.example.com", "aria-label": t("Address for links") });
    addr.onchange = () => save({ share_address: addr.value.trim() }).then(askWay);
    return h("section", { class: "card" }, h("h2", { class: "sub" }, t("Share links")),
      setRow(t("Allow share links"), t("Send one file to someone for a set time"), toggle(s.share_links, t("Allow share links"), (v) => save({ share_links: v }).then(askWay).then(draw))),
      s.share_links ? [
        h("div", { class: "seg wrap", role: "group", "aria-label": t("How links open") },
          chip(t("Through Home Assistant"), via === "ha", () => choose("ha"), null, "sm"),
          chip(t("My own address"), via === "own", () => choose("own"), null, "sm")),
        way?.via === via ? wayNote(way, true) : null,
        via === "own" ? [
          h("label", { class: "field" }, t("Address for links"), addr),
          S.me.mode === "standalone" ? null : h("div", { class: "muted", style: { fontSize: "13px", lineHeight: "18px" } }, t("In Home Assistant, open this App's Configuration, then Network, and type 8100 next to Share links.")),
        ] : null,
        setRow(t("Tell me about downloads"), t("A notification in Home Assistant"), toggle(s.notify_downloads, t("Tell me about downloads"), (v) => save({ notify_downloads: v }))),
        h("a", { href: "#", style: { fontSize: "14px", fontWeight: 600, textDecoration: "none" }, onclick: (e) => { e.preventDefault(); activeLinks(); } }, t("Active links")),
      ] : null);
  }

  function automations() {
    const s = adminData.settings;
    const watch = s.watch || [];
    return h("section", { class: "card" }, h("h2", { class: "sub" }, t("Automations")),
      h("div", { class: "row-flex", style: { gap: "12px" } }, tile("folder", 40, 20, "history"),
        h("div", { class: "grow" }, h("div", { style: { fontSize: "15px", fontWeight: 600 } }, t("Rules")), h("div", { class: "muted", style: { fontSize: "13px" } }, t("Tidy folders and send files to a server on their own"))),
        btn(t("Open"), () => go("rules"), "sm")),
      h("div", { style: { display: "flex", flexDirection: "column", gap: "6px" } },
        h("div", { style: { fontSize: "15px", fontWeight: 600 } }, t("Watch for new files")),
        h("div", { class: "muted", style: { fontSize: "13px" } }, t("Each new file in these folders tells Home Assistant, so an automation can act on it.")),
        watch.map((v) => h("div", { class: "row-flex", style: { gap: "10px" } }, icon("eye", 18), h("span", { class: "grow", style: { fontSize: "14px", overflowWrap: "anywhere" } }, prettyPath(v)),
          ibtn(t("Remove"), "close", () => save({ watch: watch.filter((x) => x !== v) }).then(draw), { class: "bare" }))),
        btn(t("Add a folder"), () => pickLocalFolder((p) => save({ watch: [...new Set([...watch, p])] }).then(draw)), "sm", "plus")),
      h("div", { style: { display: "flex", flexDirection: "column", gap: "6px" } },
        h("div", { style: { fontSize: "15px", fontWeight: 600 } }, t("Key for automations")),
        h("div", { class: "muted", style: { fontSize: "13px" } }, S.me.mode === "app"
          ? t("Home Assistant finds the App by itself. The key is only needed to connect it by hand.")
          : t("Add the Roost File Manager integration in Home Assistant and paste this key with the App's address.")),
        h("div", { class: "row-flex wrap", style: { gap: "8px" } }, btn(t("Show the key"), showKey, "sm", "key"), btn(t("Make a new key"), newKey, "sm", "refresh"))));
  }

  async function showKey() {
    try {
      const r = await get("svc/token");
      sheet(() => [sheetTitle(t("Key for automations"), t("Keep it private: it lets automations work with your files.")),
        h("code", { style: { overflowWrap: "anywhere", fontSize: "14px", padding: "12px", background: "var(--soft)", borderRadius: "12px" } }, r.token),
        btn(t("Copy"), () => navigator.clipboard?.writeText(r.token).then(() => toast(t("Copied."))), "primary big", "copy")]);
    } catch (e) { fail(e); }
  }

  async function newKey() {
    if (!(await ask(t("Make a new key?"), t("The old key stops working at once. Connect the integration again with the new one."), [{ label: t("Make a new key"), value: true, cls: "danger" }, { label: t("Cancel"), value: false }]))) return;
    try { await post("svc/token"); showKey(); } catch (e) { fail(e); }
  }

  async function activeLinks() {
    try {
      let r = await get("shares");
      sheet((close, redraw) => [
        sheetTitle(t("Active links"), t("{n} links", { n: r.shares.length })),
        r.shares.map((s) => h("div", { class: "row-flex" }, h("div", { class: "grow" }, h("div", { style: { fontWeight: 600 } }, s.count > 1 ? `${s.name} (${s.count})` : s.name), h("div", { class: "muted", style: { fontSize: "13px" } }, t("By {who} · {n} downloads · ends {when}", { who: s.by, n: s.downloads, when: new Date(s.expires * 1000).toLocaleString() }))),
          btn(t("Stop"), () => import("../api.js").then((a) => a.del(`shares/${s.id}`)).then(() => get("shares")).then((n) => { r = n; redraw(); }).catch(fail), "sm danger"))),
        r.shares.length ? btn(t("Stop all"), () => import("../api.js").then((a) => a.del("shares/all")).then(close), "danger") : h("div", { class: "muted" }, t("No links are active.")),
      ]);
    } catch (e) { fail(e); }
  }

  async function activity() {
    try {
      const r = await get("activity", { limit: 200 });
      sheet(() => [
        sheetTitle(t("Activity log"), t("The last {n} things done", { n: r.entries.length })),
        h("div", { style: { display: "flex", flexDirection: "column", gap: "8px" } }, r.entries.map((e) => h("div", { class: "job" },
          h("div", { class: "row-flex", style: { fontSize: "14px" } }, h("b", { class: "grow" }, `${e.user} · ${t(e.action)}`), h("span", { class: "muted", style: { fontSize: "12px" } }, ago(e.at))),
          e.path ? h("div", { class: "muted", style: { fontSize: "12px", overflowWrap: "anywhere" } }, e.path + (e.detail ? ` → ${e.detail}` : "")) : null))),
      ]);
    } catch (e) { fail(e); }
  }

  function draw() {
    const tablet = isTablet();
    const left = [look(), adminData ? people() : null, adminData ? automations() : null];
    // The FTP card is made once, so redrawing Settings doesn't lose what you were changing in it.
    if (adminData && !ftpBox) ftpBox = ftpCard();
    const right = adminData ? [folders(), safety(), shares(), ftpBox] : [];
    // An admin's page waits for its settings, so the cards never jump into place after showing.
    const waiting = admin && !adminData;
    const about = h("div", { class: "muted", style: { fontSize: "12px", textAlign: "center" } }, `Roost File Manager ${S.me.version}`);
    swap(root,
      h("div", { class: "pad" }, h("div", { class: "row-flex head" }, backBtn(),
        h("div", { class: "grow ttl" }, h("h1", { class: "title small" }, t("Settings")), h("span", { class: "muted" }, "Roost File Manager")), pageMenu("settings"))),
      h("div", { class: "scroll", style: { padding: "14px 20px 110px" } },
        waiting ? h("div", { class: "empty" }, t("Opening…")) : tablet && adminData ? h("div", { class: "cols" }, h("div", null, left), h("div", null, right)) : h("div", { style: { display: "flex", flexDirection: "column", gap: "14px" } }, left, right),
        h("div", { style: { marginTop: "14px" } }, about)),
      tabbar("settings"));
  }

  draw();
  if (admin) get("settings").then((d) => {
    const same = lastAdmin && JSON.stringify(lastAdmin) === JSON.stringify(d);
    lastAdmin = structuredClone(d);
    if (same && adminData) return;
    adminData = d; draw();
  }).catch(fail);
  return { el: root };
}
