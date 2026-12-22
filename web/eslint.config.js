// Only one thing is checked: a name used without being defined or imported (that page would crash).
import globals from "globals";
export default [{ files: ["src/**/*.js"], languageOptions: { globals: { ...globals.browser } }, linterOptions: { reportUnusedDisableDirectives: "off" }, rules: { "no-undef": "error" } }];
