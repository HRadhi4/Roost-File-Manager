// Roost File Manager: the app frame. Screens live in ./screens.
import "./style.css";
import { get, post } from "./api.js";
import { setLang, browserLang, t } from "./i18n.js";
import { h, icon, ibtn, setRoot, toast } from "./ui.js";
import { S, subscribe } from "./state.js";
import { browseScreen } from "./screens/browse.js";
import { homeScreen } from "./screens/home.js";
import { recentScreen } from "./screens/recent.js";
import { binScreen } from "./screens/bin.js";
import { settingsScreen } from "./screens/settings.js";
import { rulesScreen } from "./screens/rules.js";
import { networkScreen } from "./screens/network.js";
import { searchScreen } from "./screens/search.js";
import { storageScreen } from "./screens/storage.js";
import { collectionScreen } from "./screens/collection.js";
import { startJobWatch } from "./jobs.js";

const app = document.getElementById("app");
setRoot(app);

export const isTablet = () => window.innerWidth >= 760;

// ---------- theme ----------
const media = window.matchMedia("(prefers-color-scheme: dark)");
export function applyTheme() {
  const pref = S.prefs?.theme || "system";
  const dark = pref === "dark" || (pref === "system" && media.matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}
media.addEventListener("change", applyTheme);

export async function savePrefs(patch) {
  S.prefs = { ...S.prefs, ...patch };
  applyTheme();
  await setLang(S.prefs.lang || browserLang());
  try { S.prefs = await post("prefs", S.prefs); } catch (e) { toast(t(e.message), { bad: true }); }
}

// ---------- routing (the address after # keeps Back working) ----------
export function go(hash, { replace = false } = {}) {
  if (location.hash === "#" + hash) return render();
  // replace: move within one page (like going deeper in the Storage map) without adding a Back step.
  if (replace) { history.replaceState(history.state, "", "#" + hash); render(); }
  else location.hash = hash;
}

/** The Back arrow at the top left of a page. */
export const backBtn = (fn = goBack, label = t("Back")) => ibtn(label, "arrow-left", fn, { class: "bare" });

/** Back: to the page you came from, or to Files when there is none. */
export function goBack() {
  if (history.state?.rfm > 0) history.back();
  else go("files");
}

function route() {
  const raw = decodeURIComponent(location.hash.replace(/^#\/?/, ""));
  const [head, ...rest] = raw.split("/");
  const tail = rest.join("/");
  return { head: head || "files", tail };
}

export const TABS = [
  ["files", "Files", "folder"],
  ["recent", "Recent", "history"],
  ["network", "Network", "network-drive"],
  ["bin", "Bin", "bin"],
  ["settings", "Settings", "settings"],
];

export function tabbar(active) {
  return h("nav", { class: "tabbar hide-kiosk", "aria-label": t("Main") },
    TABS.map(([id, label, ic]) =>
      h("button", { class: active === id ? "on" : "", "aria-current": active === id ? "page" : null, onclick: () => go(id === "files" ? "files" : id) }, icon(ic, 22), t(label))));
}

/** A screen that loads its code only when opened (the editor and viewers are big). */
// ---------- after an update ----------
// Parts of the App load when first needed, and their file names change with every version.
// A page opened before an update can't find the old parts any more: then it reloads once,
// which brings the new version, instead of showing an empty screen.
const isLoadFailure = (e) => /dynamically imported module|Importing a module script failed|error loading dynamically imported/i.test(String(e?.message || e));
export function reloadForUpdate() {
  const key = "rfm-reloaded-for";
  const v = S.me?.version || "";
  try { if (sessionStorage.getItem(key) === v + location.hash) return false; sessionStorage.setItem(key, v + location.hash); } catch {}
  location.reload();
  return true;
}
window.addEventListener("unhandledrejection", (ev) => { if (isLoadFailure(ev.reason) && reloadForUpdate()) ev.preventDefault(); });

/** When the page comes back into view, check whether the App was updated meanwhile. */
let checkingVersion = false;
document.addEventListener("visibilitychange", async () => {
  if (document.hidden || !S.me || checkingVersion) return;
  checkingVersion = true;
  try {
    const me = await get("me");
    if (me.version && me.version !== S.me.version) {
      toast(t("Roost File Manager was updated."), { ms: 30000, action: { label: t("Reload"), run: () => location.reload() } });
    }
  } catch {} finally { checkingVersion = false; }
});

function lazy(load) {
  const holder = h("div", { class: "screen" }, h("div", { class: "empty" }, t("Opening…")));
  const box = { el: holder, cleanup: () => {} };
  load().then((sc) => { holder.replaceWith(sc.el); box.cleanup = () => sc.cleanup?.(); }).catch((e) => {
    if (isLoadFailure(e) && reloadForUpdate()) return;
    holder.replaceChildren(h("div", { class: "empty" }, t(e.message)));
  });
  return { el: holder, cleanup: () => box.cleanup() };
}

let current = null;
let lastRoute = "";
export function render() {
  const { head, tail } = route();
  const tablet = isTablet();
  document.body.classList.toggle("tablet", tablet);
  app.classList.toggle("tablet", tablet);
  current?.cleanup?.();
  // Redrawing the same page (after a change) keeps where you had scrolled to.
  const samePage = lastRoute === location.hash;
  const tops = samePage ? [...app.querySelectorAll(".screen .scroll")].map((el) => el.scrollTop) : [];
  if (lastRoute !== location.hash) {
    // Choosing doesn't carry over to another folder.
    if (route().tail !== lastRoute.replace(/^#\/?[^/]*\/?/, "")) { S.selection.clear(); S.selecting = false; }
    lastRoute = location.hash;
  }
  let screen;
  switch (head) {
    case "files": screen = tail ? browseScreen(tail) : homeScreen(); break;
    case "recent": screen = recentScreen(); break;
    case "network": screen = networkScreen(tail); break;
    case "bin": screen = binScreen(); break;
    case "settings": screen = settingsScreen(); break;
    case "rules": screen = rulesScreen(tail); break;
    case "search": screen = searchScreen(tail); break;
    case "storage": screen = storageScreen(tail); break;
    case "collection": screen = collectionScreen(tail); break;
    case "edit": screen = lazy(() => import("./screens/editor.js").then((m) => m.editorScreen(tail))); break;
    case "view": screen = lazy(() => import("./screens/viewer.js").then((m) => m.viewerScreen(tail))); break;
    default: screen = homeScreen();
  }
  current = screen;
  // Messages and open windows stay up: a choice made in a window updates the screen behind it.
  const keep = [...app.querySelectorAll(samePage ? ":scope > .toast, :scope > .sheet-wrap" : ":scope > .toast")];
  // The full screen button sits in the same corner on every screen.
  app.replaceChildren(screen.el, fsCorner, ...keep);
  showFullState();
  if (tops.length) [...screen.el.querySelectorAll(".scroll")].forEach((el, i) => { if (tops[i]) el.scrollTop = tops[i]; });
}

subscribe(() => render());
// Each page we open gets a step number, so Back knows whether the page before is one of ours.
let depth = history.state?.rfm ?? 0;
if (history.state?.rfm == null) history.replaceState({ ...(history.state || {}), rfm: 0 }, "");
window.addEventListener("hashchange", () => {
  if (history.state?.rfm == null) history.replaceState({ ...(history.state || {}), rfm: depth + 1 }, "");
  depth = history.state.rfm;
  render();
});
window.addEventListener("popstate", () => { depth = history.state?.rfm ?? depth; });
let lastTablet = isTablet();
window.addEventListener("resize", () => {
  if (isTablet() !== lastTablet) {
    lastTablet = isTablet();
    render();
  }
});

// ---------- full screen (inside Home Assistant too) ----------
export function toggleFullscreen() {
  const d = document;
  if (d.fullscreenElement) return d.exitFullscreen();
  if (document.body.classList.contains("kiosk")) { document.body.classList.remove("kiosk"); return showFullState(); }
  const el = d.documentElement;
  const kiosk = () => { document.body.classList.add("kiosk"); showFullState(); };
  if (el.requestFullscreen) el.requestFullscreen().catch(kiosk);
  else kiosk();
}
const isFull = () => !!document.fullscreenElement || document.body.classList.contains("kiosk");

/** The full screen button: it shows "make it bigger" or "make it smaller", whichever fits right now. */
export function fullBtn() {
  const b = h("button", { class: "ibtn fsbtn", onclick: toggleFullscreen });
  paintFull(b);
  return b;
}
function paintFull(b) {
  const full = isFull();
  const label = full ? t("Leave full screen") : t("Full screen");
  b.setAttribute("aria-label", label);
  b.title = label;
  b.setAttribute("aria-pressed", full ? "true" : "false");
  b.replaceChildren(icon(full ? "collapse" : "expand", 20));
}
function showFullState() { document.querySelectorAll(".fsbtn").forEach(paintFull); }
const fsCorner = h("div", { class: "fs-corner" }, fullBtn());
document.addEventListener("fullscreenchange", showFullState);

// ---------- start ----------
async function start() {
  try {
    const me = await get("me");
    S.me = me;
    S.prefs = me.prefs;
    await setLang(S.prefs.lang || browserLang());
    applyTheme();
    startJobWatch();
    render();
  } catch (e) {
    await setLang(browserLang());
    app.replaceChildren(h("div", { class: "empty", style: { height: "100%", justifyContent: "center" } },
      h("div", { class: "big" }, icon("lock", 48, 0.3)), h("h1", { class: "title small" }, t("Roost File Manager")), h("p", null, t(e.message))));
  }
}
start();
