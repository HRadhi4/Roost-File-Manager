// Plain help for every page ("What can I do here?"), tips that show once, and the network folder guide.
import { t } from "./i18n.js";
import { h, icon, ibtn, btn, sheet, sheetTitle } from "./ui.js";
import { S } from "./state.js";
import { savePrefs } from "./main.js";

/** Each page: [icon, line] pairs, written for someone who has never used a file manager. */
const HELP = {
  home: [
    ["folder", "Your places are the big tiles. Tap one to open it."],
    ["search", "Search finds files and folders by name in all your places."],
    ["image", "By type shows every photo, video, song or document together, wherever it is kept."],
    ["grid", "Storage shows what fills your space. Tap Storage map to see which folders are biggest."],
  ],
  folder: [
    ["folder", "Tap a folder to open it, and a file to look at it or change it."],
    ["select-box", "Press and hold (or right-click) to choose several. Then copy, move or delete them together."],
    ["more", "The ··· button shows everything you can do with one file: rename, share, lock, hide and more."],
    ["upload", "Upload puts files from this phone or computer here. You can also drag files onto the page."],
    ["undo", "Made a mistake? Delete, move and copy can be undone from the message that shows after."],
  ],
  storage: [
    ["grid", "The bar shows how much this folder uses, everything else, and what is free."],
    ["folder", "Folders are listed biggest first. Tap one to look inside it."],
    ["arrow-left", "Back goes up one folder at a time."],
    ["copy", "Copies of the same file finds files saved more than once, so you can free space."],
  ],
  recent: [["history", "Files you opened or changed lately. Tap one to open it again."]],
  bin: [
    ["bin", "Deleted files wait here before they are gone for good."],
    ["undo", "Restore puts a file back exactly where it was."],
  ],
  network: [
    ["network-drive", "Open folders on another computer or storage box, and copy files to and from it."],
    ["plus", "Connect adds one. You need its address, user name and password."],
    ["info", "A Windows shared folder is added in Home Assistant itself. Press the guide below to see how."],
  ],
  settings: [
    ["settings", "Look and language are just for you."],
    ["lock", "Admins choose which folders each person can open, and whether they can change them."],
    ["network-drive", "Let other devices in opens your folders to apps on a phone, computer or TV."],
  ],
  editor: [
    ["check", "Problems shows mistakes as you type, in plain words, on the line where they are."],
    ["undo", "Undo goes back step by step to when you opened the file."],
    ["save", "Save is checked first. If something is wrong, nothing is changed."],
    ["plus", "Add a ready piece puts in a whole block (an automation, a trigger) so you only fill in the blanks."],
  ],
};

/** The small "What can I do here?" button. */
/** boxed: the same framed look as the buttons next to it (in the folder header). */
export const helpBtn = (page, boxed = false) => ibtn(t("What can I do here?"), "info", () => showHelp(page), { class: boxed ? "" : "bare" });

export function showHelp(page) {
  sheet((close) => [
    sheetTitle(t("What can I do here?")),
    h("div", { style: { display: "flex", flexDirection: "column", gap: "14px" } }, (HELP[page] || HELP.folder).map(([ic, line]) =>
      h("div", { class: "row-flex", style: { gap: "12px", alignItems: "flex-start" } },
        h("div", { class: "tile k-folder", style: { width: "36px", height: "36px", flex: "none" } }, icon(ic, 20, 0.3)),
        h("div", { style: { fontSize: "15px", lineHeight: "22px", paddingTop: "6px" } }, t(line))))),
    page === "network" ? btn(t("Add a Windows shared folder"), () => { close(); networkFolderGuide(); }, "", "network-drive") : null,
    btn(t("Got it"), close, "primary big"),
  ]);
}

/** A tip shown once, until "Got it". */
export function tip(id, text) {
  if ((S.prefs.tips_seen || []).includes(id)) return null;
  const el = h("div", { class: "tipcard", role: "note" }, icon("info", 20, 0.3), h("div", { class: "grow" }, text),
    btn(t("Got it"), () => { el.remove(); savePrefs({ tips_seen: [...(S.prefs.tips_seen || []), id] }); }, "sm"));
  return el;
}

/** Step by step: adding a Windows or storage-box shared folder through Home Assistant. */
export function networkFolderGuide() {
  const steps = [
    t("Open Home Assistant's storage settings with the button below."),
    t("Press Add network storage."),
    t("Give it a name, and choose Media if it holds photos, videos or music, or Share for anything else."),
    t("Type the computer's address (for example 192.168.1.20) and the shared folder's name."),
    t("Choose Windows / Samba for a Windows computer or most storage boxes, and type the user name and password you use on that computer."),
    t("Press Connect. Come back here: the folder is now inside Media or Shared."),
  ];
  sheet(() => [
    sheetTitle(t("Add a Windows shared folder"), t("Or a folder from a storage box (NAS) on your network")),
    h("ol", { class: "steps" }, steps.map((s) => h("li", null, s))),
    S.me.mode === "app" && S.me.user.admin
      ? btn(t("Open storage settings"), () => openHaPage("/config/storage"), "primary big", "arrow-right")
      : h("div", { class: "note" }, icon("lock", 18), S.me.mode === "app" ? t("Only a Home Assistant admin can add network storage.") : t("Add it to the folders this program is allowed to open, then it shows here.")),
  ]);
}

/** Open a Home Assistant page around the App the way Home Assistant itself does: instantly, without
 *  reloading. Only the fixed path given here is used. Falls back to a normal page load. */
function openHaPage(path) {
  try {
    const top = window.top;
    if (top !== window && top.location.origin === location.origin) {
      top.history.pushState(null, "", path);
      top.dispatchEvent(new CustomEvent("location-changed", { detail: { replace: false } }));
      return;
    }
  } catch {}
  window.open(path, "_top");
}
