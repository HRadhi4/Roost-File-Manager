// What the app remembers while it is open.
export const S = {
  me: null,
  prefs: { theme: "system", lang: "", view: "list", favourites: [], recent: [] },
  /** Copy or cut waiting to be pasted: {op: "copy"|"move", paths: []} */
  clipboard: null,
  selection: new Set(),
  selecting: false,
  jobs: [],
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
