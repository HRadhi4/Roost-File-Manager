// Words on screen. English is the key; other languages map from it.
import { AR } from "./lang/ar.js";

const LANGS = { ar: AR };
// A few English words that need a different key because they mean two things.
const EN = { "Free crop": "Free" };
let lang = "en";

export function setLang(l) {
  lang = LANGS[l] ? l : "en";
  document.documentElement.lang = lang;
  document.documentElement.dir = lang === "ar" ? "rtl" : "ltr";
}

export const getLang = () => lang;
export const isRtl = () => lang === "ar";

export function t(key, vars) {
  let s = (LANGS[lang] && LANGS[lang][key]) || (lang === "en" && EN[key]) || key;
  if (vars) for (const [k, v] of Object.entries(vars)) s = s.replaceAll(`{${k}}`, String(v));
  return s;
}

/** Task titles come from the server in English ("Copying 3 items to Studio"). */
export function tJob(title) {
  const pats = [
    [/^(Copying|Moving) (\d+) items? to (.+)$/, (m) => t(`${m[1]} {n} {items} to {where}`, { n: m[2], where: m[3] })],
    [/^Extracting (.+)$/, (m) => t("Extracting {name}", { name: m[1] })],
    [/^Making (.+)$/, (m) => t("Making {name}", { name: m[1] })],
    [/^Copying (\d+) from the network$/, (m) => t("Copying {n} from the network", { n: m[1] })],
    [/^Copying (\d+) to the network$/, (m) => t("Copying {n} to the network", { n: m[1] })],
  ];
  for (const [re, f] of pats) {
    const m = re.exec(title);
    if (m) return f(m);
  }
  return t(title);
}
