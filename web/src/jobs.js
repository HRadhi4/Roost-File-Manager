// Following long tasks (copying, extracting, zipping) with a progress card that can pause and cancel.
import { get, post } from "./api.js";
import { t, tJob } from "./i18n.js";
import { h, icon, btn, toast } from "./ui.js";
import { changed } from "./state.js";

const watching = new Map(); // id → {onDone}
let timer = null;
let card = null;

export function startJobWatch() {}

export function track(id, opts = {}) {
  watching.set(id, { ...opts, since: Date.now() });
  tick();
}

function secs(n) {
  if (n == null) return "";
  if (n < 60) return t("about {n} seconds left", { n: Math.max(1, Math.round(n)) });
  return t("about {n} minutes left", { n: Math.round(n / 60) });
}

async function tick() {
  clearTimeout(timer);
  if (!watching.size) {
    card?.remove();
    card = null;
    return;
  }
  for (const [id, opts] of [...watching]) {
    let j;
    try { j = await get(`jobs/${id}`); } catch { watching.delete(id); continue; }
    if (j.state === "running") {
      // Something that takes only a moment (opening a file from a server) doesn't flash the card.
      if (Date.now() - opts.since > (opts.quick ? 700 : 0)) show(j);
      continue;
    }
    watching.delete(id);
    if (j.state === "done") {
      if (!opts.quiet) toast(opts.doneMsg || t("Done: {title}", { title: tJob(j.title) }));
      opts.onDone?.(j.result);
    } else if (j.state === "failed") toast(j.error?.startsWith("It stopped: ") ? `${t("It stopped:")} ${j.error.slice(12)}` : t(j.error || "It stopped."), { bad: true, ms: 8000 });
    else toast(t("Stopped."));
    if (j.state !== "done") opts.onStop?.(j);
    if (!opts.quick) changed();
  }
  if (!watching.size) {
    card?.remove();
    card = null;
    return;
  }
  const young = [...watching.values()].some((o) => o.quick && Date.now() - o.since < 2000);
  timer = setTimeout(tick, young ? 150 : 700);
}

function show(j) {
  const app = document.getElementById("app");
  const pct = j.percent || 0;
  const n = h("div", { class: "progressbar", role: "status", "aria-live": "polite" },
    h("div", { class: "tile k-folder" }, icon("copy", 22)),
    h("div", { class: "grow", style: { display: "flex", flexDirection: "column", gap: "6px" } },
      h("div", { class: "row-flex", style: { fontSize: "14px" } }, h("span", { style: { fontWeight: 600 }, class: "grow" }, tJob(j.title)),
        h("span", { class: "muted" }, `${pct}%` + (j.seconds_left != null ? " · " + secs(j.seconds_left) : ""))),
      h("div", { class: "bar" }, h("div", { style: { width: pct + "%" } })),
      j.current ? h("div", { class: "muted", style: { fontSize: "12px", overflowWrap: "anywhere" } }, j.current) : null),
    btn(j.paused ? t("Go on") : t("Pause"), () => post(`jobs/${j.id}`, { action: j.paused ? "resume" : "pause" }).then(tick), "sm", j.paused ? "play" : "pause"),
    btn(t("Cancel"), () => post(`jobs/${j.id}`, { action: "cancel" }).then(tick), "sm"));
  if (card && card.isConnected) card.replaceWith(n);
  else app.append(n);
  card = n;
}
