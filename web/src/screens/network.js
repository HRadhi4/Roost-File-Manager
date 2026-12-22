// Network places (the Connect mockup): FTP, FTPS and SFTP servers, NAS shares added in Home Assistant,
// browsing them, and the second pane in two-pane mode.
import { get, post, del } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, ibtn, chip, btn, toggle, tile, bytes, when, sheet, sheetTitle, toast, ask, swap } from "../ui.js";
import { S, changed, rootLabel, parentOf } from "../state.js";
import { tabbar, go, backBtn, isTablet } from "../main.js";
import { pageMenu, networkFolderGuide } from "../help.js";
import { fail, setRow, prettyPath, openEntry, peek } from "../actions.js";
import { track } from "../jobs.js";

let cache = null;
async function places() {
  if (!cache) cache = await get("net");
  return cache;
}

export function networkScreen(tail) {
  if (tail === "new" || tail.startsWith("edit/")) return formScreen(tail === "new" ? null : tail.slice(5));
  if (tail) {
    const i = tail.indexOf("/");
    return remoteScreen(i < 0 ? tail : tail.slice(0, i), i < 0 ? "" : tail.slice(i + 1));
  }
  const root = h("div", { class: "screen" });
  const draw = (d) => {
    swap(root,
      h("div", { class: "pad" }, h("div", { class: "row-flex head" }, backBtn(), h("div", { class: "grow ttl" }, h("h1", { class: "title small" }, t("Network")), h("span", { class: "muted" }, t("Servers and shared folders"))), pageMenu("network"),
        // On a phone the Connect button sits under the title, full width, so nothing gets squeezed.
        d?.admin && isTablet() ? btn(t("Connect"), () => go("network/new"), "primary", "plus") : null)),
      h("div", { class: "scroll", style: { padding: "14px 20px 110px", display: "flex", flexDirection: "column", gap: "14px" } },
        d?.admin && !isTablet() ? btn(t("Connect"), () => go("network/new"), "primary big", "plus") : null,
        !d ? h("div", { class: "empty" }, t("Opening…")) : [
          d.places.length ? h("section", { class: "card", style: { padding: "8px 0" } }, d.places.map((p) => h("div", { class: "frow", onclick: () => go(`network/${p.id}`) }, tile("nas"),
            h("div", { class: "grow" }, h("div", { class: "name" }, p.name || p.host), h("div", { class: "meta" }, `${p.kind.toUpperCase()} · ${p.host}${p.folder ? " · " + p.folder : ""}`)),
            ibtn(t("Change"), "pencil", (e) => { e.stopPropagation(); go(`network/edit/${p.id}`); }, { class: "bare" })))) : null,
          d.shared.length ? h("section", { class: "card" }, h("h2", { class: "sub" }, t("Shared folders from Home Assistant")),
            d.shared.map((s) => h("div", { class: "frow", style: { paddingInline: 0 }, onclick: () => go(`files/${s.path}`) }, tile("nas"),
              h("div", { class: "grow" }, h("div", { class: "name" }, s.name), h("div", { class: "meta" }, `${s.kind.toUpperCase()} · ${prettyPath(s.path)}`))))) : null,
          // A Windows shared folder is added through Home Assistant; the guide walks through it.
          h("button", { class: "card frow", style: { padding: "14px", textAlign: "start" }, onclick: networkFolderGuide }, tile("nas"),
            h("div", { class: "grow", style: { display: "flex", flexDirection: "column", gap: "2px" } }, h("span", { style: { fontSize: "15px", fontWeight: 600 } }, t("Add a Windows shared folder")),
              h("span", { class: "muted", style: { fontSize: "13px" } }, t("Or a storage box (NAS). Step by step, about two minutes."))), icon("chevron-right", 20, 0)),
          !d.admin ? h("div", { class: "note warn" }, icon("lock", 18), t("Only an admin can connect servers.")) : null,
        ]),
      tabbar("network"));
  };
  draw(null);
  cache = null;
  places().then(draw).catch(fail);
  return { el: root };
}

function formScreen(id) {
  const root = h("div", { class: "screen" });
  const st = { kind: "smb", name: "", host: "", port: "", folder: "", user: "", password: "", remember: true, id: id || "" };
  const draw = () => {
    const f = (label, key, type = "text", extra = {}) => {
      const i = h("input", { type, value: st[key], autocomplete: type === "password" ? "new-password" : "off", spellcheck: "false", ...extra });
      i.oninput = () => (st[key] = i.value);
      return h("label", { class: "field" + (extra.flex ? " flex" : "") }, label, i);
    };
    const testOut = h("div");
    swap(root,
      h("div", { class: "pad" }, h("div", { class: "row-flex head" }, backBtn(() => go("network")),
        h("div", { class: "grow" }, h("h1", { class: "title small" }, t("Connect a place")), h("span", { class: "muted", style: { fontSize: "13px" } }, t("Another computer or storage box"))), pageMenu("network"))),
      h("div", { class: "scroll", style: { padding: "14px 20px 40px", display: "flex", flexDirection: "column", gap: "12px", maxWidth: "560px", width: "100%", marginInline: "auto" } },
        h("div", { style: { fontSize: "14px", fontWeight: 600 } }, t("How it connects")),
        h("div", { class: "row-flex", style: { gap: "6px" } }, [["smb", "SMB"], ["sftp", "SFTP"], ["ftps", "FTPS"], ["ftp", "FTP"]].map(([v, l]) => chip(l, st.kind === v, () => { st.kind = v; draw(); }, null, "grow sm"))),
        st.kind !== "ftp" ? h("div", { class: "muted", style: { fontSize: "13px" } }, st.kind === "smb" ? t("Shared folders on Windows computers and NAS boxes (Synology, QNAP, TrueNAS…).") : st.kind === "sftp" ? t("The safest. Most storage boxes and Linux computers have it. Not sure? Try this first.") : t("Encrypted. Some storage boxes use this.")) : null,
        f(t("Name"), "name", "text", { placeholder: "Studio NAS" }),
        h("div", { class: "row-flex", style: { alignItems: "flex-end" } }, f(t("Address"), "host", "text", { placeholder: "192.168.1.20", flex: true }),
          h("div", { style: { width: "96px", flexShrink: 0 } }, f(t("Port (optional)"), "port", "number", { placeholder: { sftp: "22", smb: "445" }[st.kind] || "21" }))),
        st.kind === "smb" ? f(t("Shared folder"), "folder", "text", { placeholder: "Photos" }) : f(t("Folder"), "folder", "text", { placeholder: "/" }),
        f(t("User name"), "user"),
        f(t("Password"), "password", "password", { placeholder: id ? t("Leave empty to keep the saved one") : t("Type the password") }),
        setRow(t("Remember password"), t("Stored encrypted on your Home Assistant"), toggle(st.remember, t("Remember password"), (v) => (st.remember = v))),
        st.kind === "ftp" ? h("div", { class: "note warn" }, icon("warning", 18), t("Plain FTP is not encrypted: passwords and files travel readable. Pick FTPS or SFTP when the server supports it.")) : null,
        st.kind === "sftp" || st.kind === "ftps" ? h("div", { class: "muted", style: { fontSize: "12px" } }, t("The first time, it remembers who the server is. If that ever changes, it won't connect, to keep you safe.")) : null,
        testOut,
        h("div", { class: "row-flex" },
          btn(t("Test"), async () => {
            testOut.replaceChildren(h("div", { class: "muted" }, t("Testing…")));
            try {
              const r = await post("net/test", { ...st, port: +st.port || 0 });
              testOut.replaceChildren(r.ok ? h("div", { class: "note ok" }, icon("check", 18), t("It works: {n} items in that folder.", { n: r.items })) : h("div", { class: "note bad" }, icon("warning", 18), t(r.error)));
            } catch (e) { testOut.replaceChildren(h("div", { class: "note bad" }, t(e.message))); }
          }, "big flex", "refresh"),
          btn(t("Save"), async () => { try { await post("net", { ...st, port: +st.port || 0 }); cache = null; go("network"); } catch (e) { fail(e); } }, "primary big flex", "save")),
        id ? btn(t("Remove this place"), async () => {
          if (await ask(t("Remove {name}?", { name: st.name }), t("Files on the server are not touched."), [{ label: t("Remove"), value: true, cls: "danger" }, { label: t("Cancel"), value: false }])) {
            await del(`net/${id}`).catch(fail);
            cache = null;
            go("network");
          }
        }, "danger") : null));
  };
  if (id) places().then((d) => { const p = d.places.find((x) => x.id === id); if (p) Object.assign(st, p, { password: "", port: String(p.port) }); draw(); }).catch(fail);
  draw();
  return { el: root };
}

/** Browse a server. */
function remoteScreen(id, path) {
  const root = h("div", { class: "screen" });
  const st = { entries: null, place: null, sel: new Set() };
  const open = (e) => (e.dir ? go(`network/${id}/${path ? path + "/" : ""}${e.name}`) : peek({ net: id, path: (path ? path + "/" : "") + e.name }, e.size));
  const draw = () => {
    const items = st.entries || [];
    swap(root,
      h("div", { class: "pad" }, h("div", { class: "row-flex head" }, backBtn(() => (path ? go(`network/${id}/${parentOf(path)}`) : go("network"))),
        h("div", { class: "grow" }, h("h1", { class: "title small" }, st.place?.name || t("Network")), h("span", { class: "muted", style: { fontSize: "13px" } }, "/" + path)),
        pageMenu("network", [{ label: t("New folder"), icon: "folder-add", run: async () => {
          const n = await import("../ui.js").then((u) => u.askText(t("New folder"), t("Name"), t("New folder"), t("Make it")));
          if (n) post(`net/${id}/act`, { action: "mkdir", path, name: n }).then(load).catch(fail);
        } }]))),
      h("div", { class: "scroll" }, h("div", { class: "rows" },
        !st.entries ? h("div", { class: "empty" }, t("Connecting…")) : items.length ? items.map((e) => {
          const p = (path ? path + "/" : "") + e.name;
          const sel = st.sel.has(p);
          return h("div", { class: `frow ${sel ? "sel" : ""}`, onclick: () => (st.sel.size ? toggleSel(p) : open(e)), oncontextmenu: (ev) => { ev.preventDefault(); toggleSel(p); } },
            tile(e.kind), h("div", { class: "grow" }, h("div", { class: "name" }, e.name), h("div", { class: "meta" }, e.dir ? t("Folder") : `${bytes(e.size)} · ${when(e.modified)}`)),
            h("button", { class: "ibtn bare", "aria-label": t("Choose {name}", { name: e.name }), onclick: (ev) => { ev.stopPropagation(); toggleSel(p); } }, icon(sel ? "check" : "select-box", 22, sel ? 0.3 : 0)));
        }) : h("div", { class: "empty" }, t("This folder is empty.")))),
      st.sel.size ? h("div", { class: "selbar" }, h("span", { class: "count grow" }, t("{n} selected", { n: st.sel.size })),
        h("button", { onclick: copyIn }, icon("download", 22), t("Copy to Home Assistant")),
        (cache?.places.length || 0) > 1 ? h("button", { onclick: copyOther }, icon("server", 22), t("Copy to another server")) : null,
        h("button", { onclick: removeSel }, icon("bin", 22), t("Delete")),
        h("button", { onclick: () => { st.sel.clear(); draw(); } }, icon("close", 22), t("Done"))) : null,
      tabbar("network"));
  };
  const toggleSel = (p) => { st.sel.has(p) ? st.sel.delete(p) : st.sel.add(p); draw(); };
  const copyIn = () => pickLocalFolder((dest) => post(`net/${id}/get`, { paths: [...st.sel], dest }).then((r) => { st.sel.clear(); draw(); track(r.job, { onDone: changed }); }).catch(fail));
  const copyOther = async () => {
    const others = (await places()).places.filter((p) => p.id !== id);
    const to = others.length === 1 ? others[0].id : await ask(t("Copy to which server?"), null, others.map((p) => ({ label: p.name || p.host, value: p.id, icon: "server" })));
    if (!to) return;
    pickRemoteFolder(to, (dest) => post("net/copy", { from: id, to, paths: [...st.sel], dest }).then((r) => { st.sel.clear(); draw(); track(r.job); }).catch(fail));
  };
  const removeSel = async () => {
    if (!(await ask(t("Delete {n} on the server?", { n: st.sel.size }), t("The server has no recycle bin, so this can't be undone."), [{ label: t("Delete"), value: true, cls: "danger" }, { label: t("Cancel"), value: false }]))) return;
    for (const p of st.sel) {
      const e = st.entries.find((x) => x.name === p.split("/").pop());
      await post(`net/${id}/act`, { action: "delete", path: p, dir: !!e?.dir }).catch(fail);
    }
    st.sel.clear();
    load();
  };
  const load = () => get(`net/${id}/list`, { path }).then((r) => { st.entries = r.entries; draw(); }).catch((e) => { fail(e); st.entries = []; draw(); });
  places().then((d) => { st.place = d.places.find((p) => p.id === id); draw(); }).catch(() => {});
  draw();
  load();
  return { el: root };
}

/** Choose a folder on a server to copy into. */
export function pickRemoteFolder(placeId, onPick) {
  let path = "";
  sheet((close) => {
    const box = h("div", { style: { display: "flex", flexDirection: "column", gap: "8px" } }, h("div", { class: "muted" }, t("Connecting…")));
    const load = async () => {
      const r = await get(`net/${placeId}/list`, { path });
      const name = cache?.places.find((p) => p.id === placeId);
      box.replaceChildren(
        h("div", { class: "row-flex" }, path ? h("button", { class: "ibtn", "aria-label": t("Up one level"), onclick: () => { path = parentOf(path); load().catch(fail); } }, icon("arrow-up", 20)) : null,
          h("b", null, `${name?.name || name?.host || t("Server")} · /${path}`)),
        h("div", { style: { maxHeight: "40vh", overflow: "auto" } }, r.entries.filter((e) => e.dir).map((e) => h("div", { class: "frow", style: { paddingInline: 0 }, onclick: () => { path = (path ? path + "/" : "") + e.name; load().catch(fail); } }, tile("folder"), h("span", { class: "name" }, e.name)))),
        btn(t("Put it here"), () => { close(); onPick(path); }, "primary big", "download"));
    };
    load().catch(fail);
    return [sheetTitle(t("Where should it go?")), box];
  });
}

/** Choose a folder in Home Assistant to copy into. */
export function pickLocalFolder(onPick, start) {
  let path = start || S.me.roots.find((r) => ["upload", "edit"].includes(r.level))?.id;
  sheet((close) => {
    const box = h("div", { style: { display: "flex", flexDirection: "column", gap: "8px" } });
    const load = async () => {
      const r = await get("list", { path });
      box.replaceChildren(
        h("div", { class: "chips" }, S.me.roots.filter((x) => x.level !== "view").map((x) => chip(t(x.label), path.split("/")[0] === x.id, () => { path = x.id; load(); }))),
        h("div", { class: "row-flex" }, parentOf(path) ? h("button", { class: "ibtn", "aria-label": t("Up one level"), onclick: () => { path = parentOf(path); load(); } }, icon("arrow-up", 20)) : null, h("b", null, prettyPath(path))),
        h("div", { style: { maxHeight: "40vh", overflow: "auto" } }, r.entries.filter((e) => e.dir).map((e) => h("div", { class: "frow", style: { paddingInline: 0 }, onclick: () => { path = e.path; load(); } }, tile("folder"), h("span", { class: "name" }, e.name)))),
        btn(t("Put it here"), () => { close(); onPick(path); }, "primary big", "download"));
    };
    load().catch(fail);
    return [sheetTitle(t("Where should it go?")), box];
  });
}

/** The right-hand pane in two-pane mode: another place in Home Assistant, or a network server. */
export function remotePane(target, { handleDrop, fileList, sortEntries }) {
  const pane = h("section", { class: "pane" });
  const st = { target, entries: null, path: "" };
  const isNet = () => st.target.startsWith("net:");
  const pickTarget = async () => {
    const d = await places().catch(() => ({ places: [] }));
    const choice = await ask(t("Show on the right"), null, [
      ...S.me.roots.map((r) => ({ label: r.label, value: r.id, icon: "folder" })),
      ...d.places.map((p) => ({ label: p.name || p.host, value: "net:" + p.id, icon: "server" })),
    ]);
    if (choice) { S.rightPane = choice; st.target = choice; load(); }
  };
  async function load() {
    st.entries = null;
    draw();
    try {
      if (isNet()) {
        const [, id, ...rest] = st.target.split(":");
        st.path = rest.join(":");
        st.entries = (await get(`net/${id}/list`, { path: st.path })).entries.map((e) => ({ ...e, path: (st.path ? st.path + "/" : "") + e.name }));
      } else {
        st.entries = (await get("list", { path: st.target })).entries;
      }
    } catch (e) { fail(e); st.entries = []; }
    draw();
  }
  const sel = new Set();
  function draw() {
    const net = isNet();
    const id = net ? st.target.split(":")[1] : null;
    const title = net ? (cache?.places.find((p) => p.id === id)?.name || t("Server")) : rootLabel(st.target.split("/")[0]);
    const sub = net ? "/" + st.path : prettyPath(st.target);
    const list = st.entries ? fileList(sortEntries(st.entries), {
      onOpen: (e) => { if (e.dir) { st.target = net ? `net:${id}:${e.path}` : e.path; S.rightPane = st.target; load(); } else if (net) peek({ net: id, path: e.path }, e.size); else openEntry(e); },
      onSelect: (e) => { sel.has(e.path) ? sel.delete(e.path) : sel.add(e.path); draw(); }, selected: sel, grid: false, dir: st.target, dragGroup: net ? `net:${id}` : "local",
    }) : h("div", { class: "empty" }, t("Opening…"));
    pane.replaceChildren(
      h("div", { class: "pane-head" }, tile(net ? "nas" : "folder", 44), h("div", { class: "grow" }, h("div", { style: { fontSize: "16px", fontWeight: 600 } }, title), h("div", { class: "muted", style: { fontSize: "13px" } }, sub)),
        ibtn(t("Up one level"), "arrow-up", () => { if (net) { const p = parentOf(st.path); st.target = `net:${id}:${p}`; } else if (parentOf(st.target)) st.target = parentOf(st.target); S.rightPane = st.target; load(); }),
        ibtn(t("Choose what shows here"), "swap", pickTarget)),
      h("div", { class: "dropzone" }, icon("download", 20), t("Drop here to copy into {where}", { where: (net ? st.path : st.target).split("/").pop() || title })),
      h("div", { class: "rows" }, list));
  }
  pane.addEventListener("dragover", (ev) => ev.dataTransfer.types.includes("application/x-roost") && ev.preventDefault());
  pane.addEventListener("drop", (ev) => {
    ev.preventDefault();
    if (isNet()) {
      let data;
      try { data = JSON.parse(ev.dataTransfer.getData("application/x-roost")); } catch { return; }
      const id = st.target.split(":")[1];
      if (data.from?.startsWith("net:")) {
        const from = data.from.slice(4);
        if (from === id && data.paths.every((p) => parentOf(p) === st.path)) return;
        return post("net/copy", { from, to: id, paths: data.paths, dest: st.path }).then((r) => track(r.job, { onDone: load })).catch(fail);
      }
      post(`net/${id}/put`, { sources: data.paths, dest: st.path }).then((r) => track(r.job, { onDone: load })).catch(fail);
    } else handleDrop(ev, st.target);
  });
  load();
  return pane;
}
