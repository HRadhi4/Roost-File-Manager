// Playing a photo, video or song on a TV or speaker: the ones in Home Assistant, and AirPlay or Google Cast from the
// browser itself where it can do that.
import { get, post } from "./api.js";
import { t } from "./i18n.js";
import { h, icon, ibtn, btn, sheet, sheetTitle, toast } from "./ui.js";
import { fail } from "./actions.js";

/**
 * The button in the header. `what()` gives the file showing now, `el` is the video or sound playing here (if any),
 * and `state()` says where it is: {at, direct}. A video being converted has no file a TV could fetch by itself.
 */
export const castBtn = (what, el = null, state = () => ({ at: el?.currentTime || 0, direct: true })) =>
  ibtn(t("Play on a TV or speaker"), "cast", () => castSheet(what(), el, state), { class: "bare" });

// What the browser offers: Safari shows AirPlay devices; Chrome and Edge show Google Cast ones.
const native = (el) => (!el ? null : el.webkitShowPlaybackTargetPicker ? "AirPlay" : el.remote?.prompt && !el.disableRemotePlayback ? "Google Cast" : null);

function castSheet(e, el, state) {
  let list = null, link = null;
  const near = native(el);
  sheet((close, redraw) => {
    if (!list) {
      get("cast").then((r) => { list = r.players; if (r.link && near) return post("cast/link", { path: e.path }).then((x) => { link = x.url; }).catch(() => {}); })
        .catch(() => { list = []; }).finally(redraw);
    }
    const row = (label, ic, run) => h("button", { class: "menurow", onclick: () => { close(); run(); } }, icon(ic, 24), label);
    const rows = [
      ...(list || []).map((p) => row(p.name, p.tv ? "tv" : "speaker", () => playOn(e, el, p))),
      link && state().direct ? row(near, "cast", () => handOver(el, link, state().at)) : null,
    ].filter(Boolean);
    return [
      sheetTitle(t("Play on a TV or speaker")),
      !list ? h("div", { class: "muted" }, t("Looking…"))
        : rows.length ? h("div", { class: "menulist" }, rows)
        : h("div", { class: "muted" }, t("No TVs or speakers found in Home Assistant. Turn them on, or add them in Home Assistant first.")),
      btn(t("Cancel"), close, "big"),
    ];
  });
}

async function playOn(e, el, p) {
  try {
    await post("cast", { path: e.path, entity_id: p.id });
    // Not twice at the same time.
    el?.pause();
    toast(t("Playing on {name}.", { name: p.name }), { ms: 10000, action: { label: t("Stop"), run: () => post("cast/stop", { entity_id: p.id }).catch(fail) } });
  } catch (er) { fail(er); }
}

/** AirPlay and Google Cast fetch the file themselves and have no sign-in, so they get an address made for this one file. */
function handOver(el, link, at) {
  const playing = !el.paused;
  el.src = link;
  el.addEventListener("loadedmetadata", () => { el.currentTime = at; if (playing) el.play().catch(() => {}); }, { once: true });
  if (el.webkitShowPlaybackTargetPicker) return el.webkitShowPlaybackTargetPicker();
  el.remote.prompt().catch((er) => {
    // Closing the browser's own list is not a problem to report.
    if (er.name !== "NotAllowedError" && er.name !== "AbortError") toast(t("No Google Cast devices found near this one."), { bad: true });
  });
}
