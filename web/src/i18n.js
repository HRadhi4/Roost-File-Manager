// Words on screen. English is the key; other languages map from it.
import { ONE } from "./lang/one.js";

// Each language is loaded only when it is picked, so the app stays small.
const LOAD = {
  ar: () => import("./lang/ar.js").then((m) => m.AR),
  fr: () => import("./lang/fr.js").then((m) => m.FR),
  es: () => import("./lang/es.js").then((m) => m.ES),
  ru: () => import("./lang/ru.js").then((m) => m.RU),
  zh: () => import("./lang/zh.js").then((m) => m.ZH),
};
/** The languages offered, each named in its own words. */
export const LANG_NAMES = [["en", "English"], ["ar", "العربية"], ["fr", "Français"], ["es", "Español"], ["ru", "Русский"], ["zh", "中文（简体）"]];
const LANGS = {};
// A few English words that need a different key because they mean two things.
const EN = { "Free crop": "Free", "Share folder": "Share" };
let lang = "en";

export async function setLang(l) {
  if (LOAD[l] && !LANGS[l]) {
    try { LANGS[l] = await LOAD[l](); } catch { l = "en"; }
  }
  lang = LANGS[l] ? l : "en";
  document.documentElement.lang = lang === "zh" ? "zh-Hans" : lang;
  document.documentElement.dir = lang === "ar" ? "rtl" : "ltr";
}

/** The language the phone or computer is set to, if we have it. */
export function browserLang() {
  for (const l of navigator.languages || [navigator.language || "en"]) {
    const two = String(l).slice(0, 2).toLowerCase();
    if (two === "en" || LOAD[two]) return two;
  }
  return "en";
}

export const getLang = () => lang;
export const isRtl = () => lang === "ar";

export function t(key, vars) {
  // A count of exactly 1 has its own words where the language needs them ("1 file").
  const one = vars && Number(vars.n) === 1 ? ONE[lang]?.[key] : null;
  let s = one || (LANGS[lang] && LANGS[lang][key]) || (lang === "en" && EN[key]) || key;
  if (vars) for (const [k, v] of Object.entries(vars)) s = s.replaceAll(`{${k}}`, String(v));
  return s;
}

/** Task titles come from the server in English ("Copying 3 items to Studio"). */
export function tJob(title) {
  const pats = [
    [/^(Copying|Moving) (\d+) items? to (.+)$/, (m) => t(`${m[1]} {n} {items} to {where}`, { n: m[2], where: m[3], items: m[2] === "1" ? "item" : "items" })],
    [/^Extracting (.+)$/, (m) => t("Extracting {name}", { name: m[1] })],
    [/^Making (.+)$/, (m) => t("Making {name}", { name: m[1] })],
    [/^Copying (\d+) from the network$/, (m) => t("Copying {n} from the network", { n: m[1] })],
    [/^Copying (\d+) to the network$/, (m) => t("Copying {n} to the network", { n: m[1] })],
    [/^Copying (\d+) between servers$/, (m) => t("Copying {n} between servers", { n: m[1] })],
    [/^Saving from (.+)$/, (m) => t("Saving from {name}", { name: m[1] })],
    [/^Opening (.+)$/, (m) => t("Opening {name}", { name: m[1] })],
    [/^Comparing (.+)$/, (m) => t("Comparing {name}", { name: m[1] })],
    [/^Bringing back (.+)$/, (m) => t("Bringing back {name}", { name: m[1] })],
    [/^Cleaning (.+)$/, (m) => t("Cleaning {name}", { name: m[1] })],
    [/^Sending (.+) to the network$/, (m) => t("Sending {name} to the network", { name: m[1] })],
  ];
  for (const [re, f] of pats) {
    const m = re.exec(title);
    if (m) return f(m);
  }
  return t(title);
}

/** What a rule did last time, as the server wrote it ("Removed 4 files (24 bytes)"). */
export function tResult(text) {
  let m;
  const size = (x) => x.replace(/\bbytes\b/, t("bytes"));
  if ((m = /^Removed (\d+) files \((.+)\)$/.exec(text))) return t("Removed {n} files ({size})", { n: m[1], size: size(m[2]) });
  if ((m = /^Sent (\d+) files \((.+)\)$/.exec(text))) return t("Sent {n} files ({size})", { n: m[1], size: size(m[2]) });
  if ((m = /^Didn't finish: (.*)$/s.exec(text))) return `${t("Didn't finish")}: ${m[1]}`;
  return text;
}
