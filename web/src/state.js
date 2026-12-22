// What the app remembers while it is open.
export const S = {
  me: null,
  prefs: { theme: "system", lang: "", view: "list", favourites: [], recent: [] },
  /** Copy or cut waiting to be pasted: {op: "copy"|"move", paths: []} */
  clipboard: null,
  selection: new Set(),
  selecting: false,
  jobs: [],
  /** Your tags, and which files and folders have them. */
  tags: { tags: [], files: {} },
  /** The photos being swiped through when they come from Photos and not from one folder. */
  gallery: null,
  /** The next picture opened starts the slideshow by itself (from an album). */
  autoShow: false,
  /** Going from the small window to the whole page: {path, at, playing}, so it carries on. */
  resume: null,
};

const subs = new Set();
export const subscribe = (f) => subs.add(f);
// Several changes at once (a job ending and its own follow-up) still redraw the screen only once.
let pending = false;
export const changed = () => {
  if (pending) return;
  pending = true;
  queueMicrotask(() => { pending = false; subs.forEach((f) => f()); });
};

import { t } from "./i18n.js";
export const rootLabel = (id) => t(S.me?.roots.find((r) => r.id === id)?.label || id);
export const levelOf = (id) => S.me?.roots.find((r) => r.id === id)?.level || "none";
export const canEdit = (path) => levelOf(path.split("/")[0]) === "edit";
export const canUpload = (path) => ["upload", "edit"].includes(levelOf(path.split("/")[0]));
export const parentOf = (p) => (p.includes("/") ? p.slice(0, p.lastIndexOf("/")) : "");
export const nameOf = (p) => p.split("/").pop();

/** Files in the order the person chose in "Sort and view" (folders first). Viewers use it too, so swiping
 *  through pictures follows the same order as the folder. */
export function sortEntries(list) {
  const by = S.prefs.sort || "name";
  const cmp = {
    name: (a, b) => a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: "base" }),
    date: (a, b) => b.modified - a.modified,
    size: (a, b) => b.size - a.size,
  }[by] || ((a, b) => a.name.localeCompare(b.name));
  return [...list].sort((a, b) => (b.dir - a.dir) || cmp(a, b));
}

/** The clean-up helper looks through Home Assistant's own folder, so it is for admins who may change it. */
export const canCleanUp = () => S.me.user.admin && canEdit("config");
