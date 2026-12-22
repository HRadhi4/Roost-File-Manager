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
    ["select-box", "Press and hold (or right-click) to select several. Then move, copy, share or delete them together."],
    ["more", "Press and hold a file, then More, for everything else you can do with it: lock, hide, favourites and more."],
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
  album: [
    ["image", "An album puts photos from different folders together. The photos stay where they are."],
    ["plus", "Add photos shows all your photos: tick the ones you want in it."],
    ["minus", "Press and hold a photo to take it out again."],
  ],
  replace: [
    ["swap", "Changes a word in all your files and dashboards at once, for example after a device got a new name."],
    ["eye", "Find shows every place first. Untick what should stay as it is."],
    ["undo", "Undo brings everything back."],
  ],
  cleanup: [
    ["bin", "Finds pictures, integrations and cards that nothing uses any more, and old copies."],
    ["eye", "Tap one to look at it. Tick the ones you want to delete."],
    ["undo", "What you delete goes to the bin, so you can still get it back."],
  ],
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
  collection: [
    ["image", "Every file of this type from all your places, newest first."],
    ["select-box", "Press and hold to select several, then move, copy or delete them."],
  ],
  search: [
    ["search", "Type part of a name. Files and folders from all your places are found."],
    ["folder", "Tap a result to open it, or its folder line to go where it is kept."],
  ],
  archive: [
    ["file-zip", "See what is inside a ZIP, RAR or other archive without opening it."],
    ["eye", "Tap a folder to go into it, or a file to look at it without extracting it."],
    ["download", "Extract all here, or tick some files and extract only those."],
    ["compare", "In a Home Assistant backup, Compare with now shows what changed since, and brings back single files."],
  ],
  viewer: [
    ["image", "Look at the file. Download keeps a copy on this phone or computer."],
    ["share", "Share makes a link others can open without signing in."],
  ],
  md: [
    ["eye", "The text is shown as a finished page. Tap a link to another file to open it."],
    ["file-code", "Open in the code editor shows the text itself, to change it."],
  ],
  table: [
    ["pencil", "Tap a cell to change it. Enter goes to the next one down, and Save keeps your changes."],
    ["sort", "Tap a column's letter to sort by it, again for the other way round, and once more to stop."],
    ["search", "Find shows only the rows that hold your words."],
  ],
  log: [
    ["warning", "Errors are red and warnings are yellow. The buttons at the top show only those."],
    ["play", "While Live is on, new lines show as soon as they are written."],
    ["arrow-up", "Scroll to the top for older lines."],
  ],
  photos: [
    ["image", "Your photos by the month they were taken. Tap one, then swipe to see the others."],
    ["search", "On a map groups them by place. The map is inside this App, so no one learns where you have been."],
    ["more", "Press and hold a photo for everything else you can do with it."],
  ],
  tag: [
    ["palette", "Everything with this tag, wherever it is kept."],
    ["more", "Press and hold a file, then More › Tags, to put a tag on it or take it off."],
  ],
  diff: [
    ["compare", "Red lines were in the backup and are gone now. Green lines are new since then."],
    ["history", "Bring it back puts the whole file back as it was in the backup."],
  ],
  music: [
    ["music", "The other songs in this folder play one after another."],
    ["repeat", "Shuffle and repeat are beside the play button; speed, sleep timer and volume are under it."],
    ["speaker", "Play on a speaker sends the song to a speaker in Home Assistant."],
  ],
  video: [
    ["play", "Tap the picture to play or pause. The buttons hide while it plays; touch it to bring them back."],
    ["subtitles", "Subtitles come from inside the video, or a file beside it with the same name (.srt or .vtt)."],
    ["camera-photo", "Save a picture of this moment keeps the picture you see, next to the video."],
  ],
  rules: [
    ["settings", "A rule does a job by itself, like moving new photos into a folder or emptying a folder every week."],
    ["plus", "New rule asks what to do, where and when, in plain steps."],
  ],
  editor: [
    ["check", "Problems shows mistakes as you type, in plain words, on the line where they are."],
    ["undo", "Undo goes back step by step to when you opened the file."],
    ["save", "Save is checked first. If something is wrong, nothing is changed."],
    ["plus", "Add a ready piece puts in a whole block (an automation, a trigger) so you only fill in the blanks."],
  ],
};

/**
 * The ⋮ button every page has in the same place (just before the full screen button): the page's extra
 * choices, then "Help with this page" last, as in most phone and computer apps.
 * items: [{ label, icon, run, on }] — on: true or false shows a tick for a setting that can be turned on.
 */
export function pageMenu(page, items = []) {
  const b = ibtn(t("More options"), "more", () => sheet((close) => [
    sheetTitle(t("Options")),
    h("div", { class: "menulist", role: "menu" },
      items.filter(Boolean).map((it) => h("button", { class: "menurow", role: it.on == null ? "menuitem" : "menuitemcheckbox", "aria-checked": it.on == null ? null : String(!!it.on), onclick: () => { close(); it.run(); } },
        icon(it.icon, 22), h("span", { class: "grow" }, it.label), it.on == null ? null : h("span", { class: "menutick" + (it.on ? " on" : "") }, it.on ? icon("check", 16, 0) : null))),
      items.filter(Boolean).length ? h("div", { class: "menusep" }) : null,
      h("button", { class: "menurow", role: "menuitem", onclick: () => { close(); showHelp(page); } }, icon("info", 22), h("span", { class: "grow" }, t("Help with this page")))),
  ]), { class: "kebab" });
  return b;
}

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
