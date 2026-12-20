// Uploading: pick files, take a photo, or drop them in. Sent in pieces and carried on after a dropped connection.
import { post, get, putChunk, ApiError } from "./api.js";
import { t } from "./i18n.js";
import { h, icon, bytes, sheet, sheetTitle, toast, ask } from "./ui.js";
import { changed, S } from "./state.js";
import { newFolder, prettyPath } from "./actions.js";

const CHUNK = 8 * 1024 * 1024;
export const queue = []; // {file, dir, sent, state: "waiting"|"sending"|"done"|"failed"|"skipped", error}
const listeners = new Set();
const notify = () => listeners.forEach((f) => f());
let running = false;

/** Add files; if some names already exist there, ask once what to do. */
export async function addFiles(files, dir) {
  if (!files.length) return;
  let conflict = "keep_both";
  try {
    const l = await get("list", { path: dir, hidden: true });
    const names = new Set(l.entries.map((e) => e.name));
    const clash = files.filter((f) => names.has(f.name));
    if (clash.length && S.me.ask_replace) {
      const a = await ask(t("{n} already there", { n: clash.length }), clash.slice(0, 3).map((f) => f.name).join(", "), [
        { label: t("Keep both"), value: "keep_both", cls: "primary" },
        { label: t("Replace them"), value: "replace" },
        { label: t("Skip them"), value: "skip" },
      ]);
      if (!a) return;
      conflict = a;
    }
  } catch {}
  for (const f of files) queue.push({ file: f, dir, sent: 0, state: "waiting", started: 0, conflict });
  notify();
  run();
}

async function run() {
  if (running) return;
  running = true;
  try {
    for (;;) {
      const item = queue.find((q) => q.state === "waiting");
      if (!item) break;
      item.state = "sending";
      item.started = Date.now();
      notify();
      try {
        await sendOne(item);
        if (item.state === "sending") item.state = "done";
        changed();
      } catch (e) {
        item.state = "failed";
        item.error = t(e.message);
      }
      notify();
    }
  } finally {
    running = false;
  }
  const failed = queue.filter((q) => q.state === "failed").length;
  if (failed) toast(t("{n} uploads didn't finish. Open Upload to try again.", { n: failed }), { bad: true });
}

async function sendOne(item) {
  const { file, dir } = item;
  const st = await post("upload/start", { dir, name: file.name, size: file.size });
  item.sent = st.offset;
  let tries = 0;
  while (item.sent < file.size) {
    const end = Math.min(item.sent + CHUNK, file.size);
    try {
      const r = await putChunk(st.id, item.sent, file.slice(item.sent, end));
      item.sent = r.offset;
      tries = 0;
      notify();
    } catch (e) {
      if (e instanceof ApiError && e.status === 409 && e.details?.offset != null) {
        item.sent = e.details.offset;
        continue;
      }
      if (e instanceof ApiError && e.status >= 400 && e.status < 500) throw e;
      // The connection dropped: wait a little and carry on from where the server says we are.
      if (++tries > 8) throw e;
      item.waiting = true;
      notify();
      await new Promise((r) => setTimeout(r, Math.min(30000, 1000 * 2 ** tries)));
      try { item.sent = (await get(`upload/${st.id}`)).offset; } catch {}
      item.waiting = false;
    }
  }
  const r = await post(`upload/${st.id}/finish`, { conflict: item.conflict });
  if (r.skipped) item.state = "skipped";
}

function eta(item) {
  const el = (Date.now() - item.started) / 1000;
  if (el < 1 || !item.sent) return "";
  const rate = item.sent / el;
  const left = (item.file.size - item.sent) / rate;
  return left < 60 ? t("about {n} seconds left", { n: Math.max(1, Math.round(left)) }) : t("about {n} minutes left", { n: Math.round(left / 60) });
}

function pick(accept, capture) {
  return new Promise((res) => {
    const i = h("input", { type: "file", multiple: !capture, accept, capture, style: { display: "none" } });
    i.onchange = () => res([...i.files]);
    document.body.append(i);
    i.click();
    setTimeout(() => i.remove(), 60000);
  });
}

/** The Upload sheet from the mockup. */
export function uploadSheet(dir) {
  let close;
  const list = h("div", { style: { display: "flex", flexDirection: "column", gap: "10px" } });
  const draw = () => {
    const items = queue.slice(-6).reverse();
    if (!items.length) return list.replaceChildren();
    const doneN = queue.filter((q) => q.state === "done").length;
    list.replaceChildren(
      h("div", { class: "row-flex", style: { fontSize: "14px", fontWeight: 600 } }, h("span", { class: "grow" }, t("Uploading")), h("span", { class: "muted", style: { fontWeight: 500 } }, t("{a} of {b}", { a: doneN, b: queue.length }))),
      items.map((q) => {
        const pct = q.file.size ? Math.round((q.sent / q.file.size) * 100) : 100;
        const done = q.state === "done";
        const state = done ? t("Done") : q.state === "failed" ? t("Didn't finish") : q.state === "skipped" ? t("Skipped") : `${pct}%`;
        const note = done ? `${bytes(q.file.size)} · ${t("checked and saved")}` : q.state === "failed" ? q.error : q.waiting ? t("If Wi-Fi drops, it carries on where it stopped") : `${bytes(q.file.size)} · ${eta(q)}`;
        return h("div", { class: "job" },
          h("div", { class: "row-flex", style: { gap: "8px", fontSize: "14px" } }, h("span", { class: "grow", style: { fontWeight: 600, overflowWrap: "anywhere" } }, q.file.name),
            h("span", { style: { color: done ? "#1F7A6E" : q.state === "failed" ? "var(--bad-fg)" : "var(--deep)", fontWeight: 500 } }, state)),
          h("div", { class: "bar " + (done ? "done" : "") }, h("div", { style: { width: (done ? 100 : pct) + "%" } })),
          h("div", { class: "muted", style: { fontSize: "12px" } }, note),
          q.state === "failed" ? h("button", { class: "btn sm", style: { alignSelf: "flex-start" }, onclick: () => { q.state = "waiting"; q.sent = 0; run(); draw(); } }, t("Try again")) : null);
      }));
  };
  listeners.add(draw);
  draw();
  close = sheet((c) => [
    sheetTitle(t("Add to {name}", { name: prettyPath(dir).split(" › ").pop() }), [t("Saving in {where}", { where: prettyPath(dir) })]),
    h("div", { class: "action-tiles" },
      h("button", { class: "main", onclick: async () => addFiles(await pick(""), dir) }, icon("upload", 30), t("Choose files")),
      h("button", { onclick: async () => addFiles(await pick("image/*,video/*", "environment"), dir) }, icon("camera-photo", 30), t("Take a photo")),
      h("button", { onclick: () => { c(); newFolder(dir); } }, icon("folder-add", 30), t("New folder"))),
    list,
  ], { onclose: () => listeners.delete(draw) });
  return close;
}

/** Let files be dropped onto an element (desktop and tablet). */
export function dropTarget(el, getDir) {
  el.addEventListener("dragover", (e) => {
    if ([...(e.dataTransfer?.types || [])].includes("Files")) {
      e.preventDefault();
      el.classList.add("dropping");
    }
  });
  el.addEventListener("dragleave", () => el.classList.remove("dropping"));
  el.addEventListener("drop", (e) => {
    el.classList.remove("dropping");
    const files = [...(e.dataTransfer?.files || [])];
    if (!files.length) return;
    e.preventDefault();
    addFiles(files, getDir());
    uploadSheet(getDir());
  });
}
