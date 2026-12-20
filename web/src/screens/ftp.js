// Settings card: let other devices in by FTP (a phone or computer app such as Files, Finder or FileZilla).
import { get, post } from "../api.js";
import { t } from "../i18n.js";
import { h, icon, chip, btn, toggle, tile, sheet, sheetTitle, toast } from "../ui.js";
import { S } from "../state.js";
import { fail } from "../actions.js";

const LEVELS = [["none", "Off"], ["view", "Look only"], ["edit", "Look and change"]];

/** The card keeps its own draft; nothing changes on the server until Save. */
export function ftpCard() {
  const box = h("section", { class: "card", style: { gap: "12px" } }, h("h2", { class: "sub" }, t("Let other devices in")), h("div", { class: "muted" }, t("Opening…")));
  let info = null;
  let draft = null;
  let password = null;

  const load = () => get("ftp").then((r) => { info = r; draft = { enabled: r.enabled, username: r.username || "home", places: { ...r.places }, encrypted_only: r.encrypted_only, address: r.address || "" }; draw(); }).catch(fail);

  async function saveIt() {
    try {
      const body = { ...draft };
      if (password) body.password = password;
      info = await post("ftp", body);
      password = null;
      toast(info.running ? t("Other devices can come in now.") : draft.enabled ? t("Saved, but other devices can't come in yet. Check the ports in the App's Network settings.") : t("Other devices can't come in."), { bad: draft.enabled && !info.running });
      draw();
    } catch (e) { fail(e); }
  }

  function askPassword() {
    sheet((close) => {
      const a = h("input", { type: "password", autocomplete: "new-password", "aria-label": t("Password") });
      const b = h("input", { type: "password", autocomplete: "new-password", "aria-label": t("Type it again") });
      return [
        sheetTitle(t("Password for other devices"), t("Your phone or computer asks for it once.")),
        h("label", { class: "field" }, t("Password"), a),
        h("label", { class: "field" }, t("Type it again"), b),
        h("div", { class: "muted", style: { fontSize: "13px" } }, t("Use at least 10 letters or numbers. It is kept only as a scrambled code.")),
        btn(t("Use this password"), () => {
          if (a.value.length < 10) return toast(t("Use at least 10 letters or numbers for this password."), { bad: true });
          if (a.value !== b.value) return toast(t("The two passwords are not the same."), { bad: true });
          password = a.value;
          close();
          draw();
        }, "primary big", "key"),
      ];
    });
  }

  function draw() {
    if (!info) return;
    const status = info.problem
      ? h("div", { class: "note bad" }, icon("warning", 18), t(info.problem))
      : info.running ? h("div", { class: "note ok" }, icon("check", 18), t("On: devices can connect now.")) : null;
    const host = draft.address || info.found_address;
    // Encrypted needs "ftpes://", which FileZilla, WinSCP and most phone apps understand; File Explorer and Finder don't.
    const enc = info.encrypted_only;
    const address = host ? `${enc ? "ftpes" : "ftp"}://${host}:${info.port}` : "";
    const copy = () => navigator.clipboard?.writeText(address).then(() => toast(t("Copied."))).catch(() => toast(address));
    const places = S.me.roots.filter((r) => r.id !== "ssl").map((r) => {
      const cur = draft.places[r.id] || "none";
      // Home Assistant's own folder (and anything read-only) can at most be looked at.
      const opts = r.writable === false || r.id === "config" ? LEVELS.slice(0, 2) : LEVELS;
      return h("div", { class: "ftp-place" },
        h("span", { class: "n" }, t(r.label)),
        h("div", { class: "seg" }, opts.map(([v, l]) => chip(t(l), cur === v, () => { if (v === "none") delete draft.places[r.id]; else draft.places[r.id] = v; draw(); }, null, "sm"))));
    });
    const name = h("input", { value: draft.username, autocomplete: "off", spellcheck: "false", "aria-label": t("Name to sign in") });
    name.oninput = () => (draft.username = name.value);
    const addr = h("input", { value: draft.address, placeholder: info.found_address || "192.168.1.20", inputmode: "decimal", "aria-label": t("Address of this Home Assistant") });
    addr.oninput = () => (draft.address = addr.value.trim());
    box.replaceChildren(
      h("div", { class: "row-flex", style: { gap: "12px" } }, tile("nas", 40, 20),
        h("div", { class: "grow" }, h("h2", { class: "sub" }, t("Let other devices in")),
          h("div", { class: "muted", style: { fontSize: "13px" } }, t("Open your folders from a phone or computer app, like Files, Finder or FileZilla."))),
        toggle(draft.enabled, t("Let other devices in"), (v) => { draft.enabled = v; draw(); })),
      draft.enabled || info.enabled ? [
        status,
        address ? h("div", { class: "ftp-addr" }, h("div", { class: "grow" }, h("div", { class: "muted", style: { fontSize: "12px" } }, t("Type this on your device")), h("b", null, address)), btn(t("Copy"), copy, "sm", "copy")) : null,
        info.enabled ? h("div", { class: "note warn" }, icon("info", 18), enc
          ? t("Windows File Explorer and Mac Finder can't open encrypted connections. Use an app like FileZilla or WinSCP and choose “FTP with explicit TLS”, or switch off “Only encrypted connections” below to use them at home.")
          : t("Works in Windows File Explorer, Mac Finder and FTP apps. Anyone on your home network could read what is sent, so use it only at home.")) : null,
        h("label", { class: "field" }, t("Name to sign in"), name),
        h("div", { class: "row-flex", style: { gap: "10px" } },
          h("div", { class: "grow" }, h("div", { style: { fontSize: "15px", fontWeight: 600 } }, t("Password")),
            h("div", { class: "muted", style: { fontSize: "13px" } }, password ? t("New password ready, press Save.") : info.has_password ? t("A password is set.") : t("No password yet."))),
          btn(info.has_password || password ? t("Change") : t("Choose one"), askPassword, "sm", "key")),
        h("div", { style: { fontSize: "15px", fontWeight: 600 } }, t("Folders it can open")),
        h("div", { class: "muted", style: { fontSize: "13px" } }, t("Protected files are never shown. Deleted files go to the recycle bin.")),
        places,
        h("div", { class: "setrow" }, h("div", { class: "grow" }, h("div", { class: "t" }, t("Only encrypted connections")), h("div", { class: "muted", style: { fontSize: "13px" } }, t("Safer. Windows File Explorer and Mac Finder can't connect this way."))),
          toggle(draft.encrypted_only, t("Only encrypted connections"), (v) => { draft.encrypted_only = v; draw(); })),
        h("details", { class: "more" }, h("summary", null, t("Details for experts")),
          h("label", { class: "field" }, t("Address of this Home Assistant"), addr),
          h("div", { class: "muted", style: { fontSize: "12px", lineHeight: "17px" } }, t("Found by itself. Type it only if devices can't connect.")),
          info.fingerprint ? h("div", { class: "muted", style: { fontSize: "12px", lineHeight: "17px", overflowWrap: "anywhere" } }, t("Certificate fingerprint (SHA-256): {fp}", { fp: info.fingerprint })) : null,
          h("div", { class: "muted", style: { fontSize: "12px", lineHeight: "17px" } }, t("It works by FTP, and by FTPS when encrypted.")),
          h("div", { class: "muted", style: { fontSize: "12px", lineHeight: "17px" } }, t("Ports: {port} and {a}–{b}. Keep them the same in the App's Network settings.", { port: info.port, a: info.passive[0], b: info.passive[1] }))),
      ] : null,
      btn(t("Save"), saveIt, "primary"));
  }

  load();
  return box;
}

