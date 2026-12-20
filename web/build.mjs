// Builds the screens into dist/ (embedded into the Rust program at compile time).
import * as esbuild from "esbuild";
import { cpSync, mkdirSync, rmSync, writeFileSync, readFileSync } from "node:fs";

rmSync("dist", { recursive: true, force: true });
mkdirSync("dist/fonts", { recursive: true });
const dev = process.argv.includes("--dev");

await esbuild.build({
  entryPoints: ["src/main.js"],
  bundle: true,
  format: "esm",
  splitting: true,
  outdir: "dist",
  entryNames: "app",
  chunkNames: "chunks/[name]-[hash]",
  minify: !dev,
  sourcemap: dev,
  target: ["es2022"],
  loader: { ".css": "css" },
  external: ["fonts/*", "*.woff2"],
  legalComments: "linked",
  logLevel: "info",
});

// The PDF reader's helper runs separately.
cpSync("node_modules/pdfjs-dist/build/pdf.worker.min.mjs", "dist/pdf.worker.min.mjs");

// Fonts, bundled so nothing loads from the internet.
const fonts = [
  ["@fontsource/inter", ["inter-latin-400-normal", "inter-latin-500-normal", "inter-latin-600-normal", "inter-latin-ext-400-normal", "inter-cyrillic-400-normal", "inter-cyrillic-500-normal", "inter-cyrillic-600-normal"]],
  ["@fontsource/space-grotesk", ["space-grotesk-latin-500-normal", "space-grotesk-latin-600-normal"]],
  ["@fontsource/jetbrains-mono", ["jetbrains-mono-latin-400-normal", "jetbrains-mono-latin-600-normal"]],
  ["@fontsource/ibm-plex-sans-arabic", ["ibm-plex-sans-arabic-arabic-400-normal", "ibm-plex-sans-arabic-arabic-500-normal", "ibm-plex-sans-arabic-arabic-600-normal"]],
];
for (const [pkg, files] of fonts) for (const f of files) cpSync(`node_modules/${pkg}/files/${f}.woff2`, `dist/fonts/${f}.woff2`);
cpSync("node_modules/@fontsource/inter/LICENSE", "dist/fonts/LICENSE-Inter.txt");

const html = readFileSync("src/index.html", "utf8").replace("__VERSION__", /^version = "([^"]+)"/m.exec(readFileSync("../server/Cargo.toml", "utf8"))[1]);
writeFileSync("dist/index.html", html);
cpSync("src/favicon.svg", "dist/favicon.svg");
console.log("built");
