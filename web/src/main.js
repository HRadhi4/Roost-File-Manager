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
import { tagScreen } from "./screens/tag.js";
import { loadTags } from "./tags.js";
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
  // Paths come here as they are; a % sign in a name ("50% off") must not be read as part of an address.
  hash = /^(files|view|pop|edit|network|storage|replace)\//.test(hash) ? hash.replaceAll("%", "%25") : hash;
  if (location.hash === "#" + hash) return render();
  // replace: move within one page (like going deeper in the Storage map) without adding a Back step.
  if (replace) { history.replaceState(history.state, "", "#" + hash); render(); }
  else location.hash = hash;
}

/** The Back arrow at the top left of a page. */
export const backBtn = (fn = goBack, label = t("Back")) => ibtn(label, "arrow-left", fn, { class: "bare" });

/** Back: to the page you came from. Opened straight at a file, with no page before it: to that file's folder. */
export function goBack() {
  const was = location.hash;
  const up = () => {
    const { head, tail } = route();
    go(["view", "pop", "edit"].includes(head) && !tail.startsWith("peek/") && tail.includes("/") ? `files/${tail.slice(0, tail.lastIndexOf("/"))}` : "files", { replace: true });
  };
  if (!(history.state?.rfm > 0)) return up();
  history.back();
  // Inside Home Assistant the browser's own list of pages is shared, and now and then a step back lands on nothing.
  setTimeout(() => { if (location.hash === was) up(); }, 600);
}

/** The next picture or song is shown in place: the address follows without adding a Back step. */
export function showing(path) {
  const { head } = route();
  history.replaceState(history.state, "", `#${head === "pop" ? "pop" : "view"}/` + path.split("/").map(encodeURIComponent).join("/"));
  if (head !== "pop") lastRoute = location.hash;
}

function route(hash = location.hash) {
  let raw = hash.replace(/^#\/?/, "");
  try { raw = decodeURIComponent(raw); } catch {}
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
// ---------- photos, videos and music open in a small window over the page ----------
let pop = null;
function closePop() {
  if (!pop) return false;
  pop.cleanup(); pop.el.remove(); pop = null;
  return true;
}
function openPop(path) {
  const box = h("section", { class: "pop" }, h("div", { class: "empty" }, t("Opening…")));
  const wrap = h("div", { class: "pop-wrap", role: "dialog", "aria-modal": "true", "aria-label": path.split("/").pop() }, box);
  // Pressing beside the window closes it; both the press and the lift must be beside it.
  let down = false;
  wrap.addEventListener("pointerdown", (e) => { down = e.target === wrap; });
  wrap.addEventListener("click", (e) => { if (e.target === wrap && down) { e.stopPropagation(); goBack(); } });
  const onKey = (e) => { if (e.key === "Escape" && !document.fullscreenElement && !document.querySelector(".sheet-wrap")) goBack(); };
  document.addEventListener("keydown", onKey);
  let done = () => {}, gone = false;
  pop = { el: wrap, cleanup: () => { gone = true; document.removeEventListener("keydown", onKey); done(); } };
  app.append(wrap);
  import("./screens/viewer.js").then((m) => { if (!gone) done = m.popView(path, box) || done; })
    .catch((e) => { if (!(isLoadFailure(e) && reloadForUpdate())) { toast(t(e.message), { bad: true }); goBack(); } });
}

export function render(fresh = true) {
  const { head, tail } = route();
  if (head === "pop") {
    // The page under the window stays as it is; opened straight at a file, that is its folder.
    if (!current || fresh) draw(lastRoute && !/^#(pop|view)\//.test(lastRoute) ? lastRoute : "#files/" + tail.split("/").slice(0, -1).join("/"));
    if (!pop) openPop(tail);
    return;
  }
  // Closing the window shows the page exactly as it was. Pages that list what was opened last are drawn again.
  if (closePop() && !fresh && lastRoute === location.hash && !["recent", "files"].includes(head + (tail ? "/" : ""))) return;
  draw(location.hash);
}
function draw(hash) {
  const { head, tail } = route(hash);
  const tablet = isTablet();
  document.body.classList.toggle("tablet", tablet);
  app.classList.toggle("tablet", tablet);
  current?.cleanup?.();
  // Redrawing the same page (after a change) keeps where you had scrolled to.
  const samePage = lastRoute === hash;
  const tops = samePage ? [...app.querySelectorAll(".screen .scroll")].map((el) => el.scrollTop) : [];
  if (lastRoute !== hash) {
    // Choosing doesn't carry over to another folder.
    if (tail !== lastRoute.replace(/^#\/?[^/]*\/?/, "")) { S.selection.clear(); S.selecting = false; }
    lastRoute = hash;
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
    case "collection": screen = tail === "photos" ? lazy(() => import("./screens/photos.js").then((m) => m.photosScreen())) : collectionScreen(tail); break;
    case "tag": screen = tagScreen(tail); break;
    case "album": screen = lazy(() => import("./screens/album.js").then((m) => m.albumScreen(tail))); break;
    case "replace": screen = lazy(() => import("./screens/replace.js").then((m) => m.replaceScreen(tail))); break;
    case "cleanup": screen = lazy(() => import("./screens/cleanup.js").then((m) => m.cleanupScreen())); break;
    case "diff": screen = lazy(() => import("./screens/diff.js").then((m) => m.diffScreen(...tail.split("\n")))); break;
    case "edit": screen = lazy(() => import("./screens/editor.js").then((m) => m.editorScreen(tail))); break;
    case "view": screen = lazy(() => import("./screens/viewer.js").then((m) => m.viewerScreen(tail))); break;
    default: screen = homeScreen();
  }
  current = screen;
  // Messages and open windows stay up: a choice made in a window updates the screen behind it.
  // They are never taken off the page and put back: that would play their opening animation again, seen as a blink.
  const keep = [...app.querySelectorAll(samePage ? ":scope > .toast, :scope > .sheet-wrap, :scope > .pop-wrap" : ":scope > .toast, :scope > .pop-wrap")];
  [...app.children].forEach((el) => { if (el !== fsCorner && !keep.includes(el)) el.remove(); });
  // The full screen button sits in the same corner on every screen.
  if (!fsCorner.isConnected) app.prepend(fsCorner);
  app.prepend(screen.el);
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
  render(false);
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
    const tags = loadTags();
    await setLang(S.prefs.lang || browserLang());
    applyTheme();
    startJobWatch();
    await tags;
    render();
  } catch (e) {
    await setLang(browserLang());
    app.replaceChildren(h("div", { class: "empty", style: { height: "100%", justifyContent: "center" } },
      h("div", { class: "big" }, icon("lock", 48, 0.3)), h("h1", { class: "title small" }, t("Roost File Manager")), h("p", null, t(e.message))));
  }
}
start();


// Words in labels (tiles, tabs, bar buttons) are never split in the middle. When one word is wider than its box,
// for example "Documents" with large phone text, the label's text gets smaller until the word fits.
const FIT = ".ktile span, .tabbar button, .selbar button, .selbar .count small, .actgrid button span, .theme-opt, .ptile .n, .seg .chip, .chips button";
let fitQueued = false;
function fitLabels() {
  fitQueued = false;
  fitNames();
  document.querySelectorAll(".tblock.small").forEach((b) => b.classList.remove("small"));
  cutNames();
  fitBlocks();
  keepChips();
  const groups = new Map();
  for (const el of document.querySelectorAll(FIT)) {
    if (!el.clientWidth) continue;
    if (el.dataset.fit) { el.style.fontSize = ""; delete el.dataset.fit; }
    let size = parseFloat(getComputedStyle(el).fontSize);
    const floor = Math.max(9, size * 0.6);
    while (el.scrollWidth > el.clientWidth + 1 && size > floor) { size -= 0.5; el.style.fontSize = size + "px"; el.dataset.fit = "1"; }
    // Labels side by side share one size, so one long word doesn't make its tile look different.
    const box = el.closest(".kinds, .tabbar, .selbar, .actgrid, .even-row, .places, .seg, .chips") || el;
    const g = groups.get(box) || { min: Infinity, els: [] };
    g.min = Math.min(g.min, size); g.els.push(el); groups.set(box, g);
  }
  for (const { min, els } of groups.values()) for (const el of els) {
    if (parseFloat(getComputedStyle(el).fontSize) > min) { el.style.fontSize = min + "px"; el.dataset.fit = "1"; }
  }
}
// File names in headers: fit in the lines they have by cutting from the middle, keeping the start and the ending.
const soft = (n) => n.replace(/([._\- ])/g, "$1\u200b");
function fitNames() {
  for (const el of document.querySelectorAll(".head h1.nm[data-name]")) {
    const name = el.dataset.name;
    const ttl = el.closest(".ttl");
    const two = !!ttl && ttl.children.length === 1 && ttl.firstElementChild.contains(el);
    el.classList.toggle("two", two);
    el.style.whiteSpace = two ? "normal" : "nowrap";
    // On one line only the width counts; on two, the height tells a third line (letters of the Arabic font reach a
    // little over their line, so a few extra pixels are not one).
    const fits = () => el.scrollWidth <= el.clientWidth + 1 && (!two || el.scrollHeight <= 48);
    if (el.textContent !== soft(name)) el.textContent = soft(name);
    if (!el.clientWidth || fits()) continue;
    const dot = name.lastIndexOf(".");
    const tail = Math.max(name.length - (dot > 0 ? dot : name.length), 0) + 6;
    let lo = 1, hi = name.length - 1, best = 1;
    while (lo <= hi) {
      const keep = (lo + hi) >> 1;
      const back = Math.min(tail, Math.max(1, keep - 3));
      el.textContent = soft(name.slice(0, keep - back)) + "…" + soft(name.slice(name.length - back));
      if (fits()) { best = keep; lo = keep + 1; } else hi = keep - 1;
    }
    const back = Math.min(tail, Math.max(1, best - 3));
    el.textContent = soft(name.slice(0, best - back)) + "…" + soft(name.slice(name.length - back));
  }
}
// Names in lists and info lines stay on one line; a name too long is cut in the middle ("custom_c…nents"),
// so its start and end both stay readable.
function cutNames() {
  for (const el of document.querySelectorAll(".cut[data-name]")) {
    const name = el.dataset.name;
    if (el.textContent !== name) el.textContent = name;
    if (!el.clientWidth || el.scrollWidth <= el.clientWidth + 1) continue;
    let lo = 2, hi = name.length - 1, best = 2;
    const cut = (k) => name.slice(0, Math.ceil(k / 2)) + "…" + name.slice(name.length - Math.floor(k / 2));
    while (lo <= hi) {
      const k = (lo + hi) >> 1;
      el.textContent = cut(k);
      if (el.scrollWidth <= el.clientWidth + 1) { best = k; lo = k + 1; } else hi = k - 1;
    }
    el.textContent = cut(best);
  }
}
// Storage map blocks keep their words only when the size fits whole and the name keeps enough letters to read.
function fitBlocks() {
  for (const el of document.querySelectorAll(".tblock")) {
    const name = el.querySelector(".tn"), size = el.querySelector(".ts");
    if (!name || !size) continue;
    const shortCut = name.textContent.includes("…") && name.textContent.length < 9;
    const over = size.scrollWidth > size.clientWidth + 1 || el.scrollHeight > el.clientHeight + 1 || shortCut || !el.clientWidth;
    el.classList.toggle("small", over);
  }
}
// Rows of place buttons stay where you left them when the page redraws, and the chosen one is always in view,
// so pressing a button far along the row doesn't throw the row back to its start.
const chipScroll = new Map();
const chipKey = (row) => [...row.querySelectorAll(".chip")].map((c) => c.textContent).join("|");
document.addEventListener("scroll", (ev) => {
  const row = ev.target;
  if (row instanceof Element && row.classList.contains("chips")) chipScroll.set(chipKey(row), row.scrollLeft);
}, { capture: true, passive: true });
function keepChips() {
  for (const row of document.querySelectorAll(".chips")) {
    if (row.dataset.kept || row.scrollWidth <= row.clientWidth) continue;
    row.dataset.kept = "1";
    const saved = chipScroll.get(chipKey(row));
    if (saved !== undefined) row.scrollLeft = saved;
    const on = row.querySelector(".chip.on");
    if (!on) continue;
    const r = row.getBoundingClientRect(), c = on.getBoundingClientRect();
    if (c.left < r.left + 8) row.scrollLeft -= r.left + 16 - c.left;
    else if (c.right > r.right - 8) row.scrollLeft += c.right - r.right + 16;
  }
}
const queueFit = () => { if (!fitQueued) { fitQueued = true; requestAnimationFrame(fitLabels); } };
// Only new elements (or something shown or hidden) can need fitting. Text that changes all the time, like typing
// in the code editor or a video's clock, is skipped, so it costs nothing while you type or watch.
new MutationObserver((records) => {
  for (const r of records) {
    if (r.target.closest?.(".cm-editor, .vbar")) continue;
    if (r.type === "attributes" || [...r.addedNodes].some((n) => n.nodeType === 1)) return queueFit();
  }
}).observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ["hidden", "data-name"] });
addEventListener("resize", queueFit);
document.fonts?.ready.then(queueFit);
