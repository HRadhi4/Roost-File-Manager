// Builds the screens into dist/ (embedded into the Rust program at compile time).
import * as esbuild from "esbuild";
import { cpSync, mkdirSync, rmSync, writeFileSync, readFileSync, readdirSync } from "node:fs";

rmSync("dist", { recursive: true, force: true });
mkdirSync("dist/fonts", { recursive: true });
const dev = process.argv.includes("--dev");

const built = await esbuild.build({
  entryPoints: ["src/main.js"],
  bundle: true,
  format: "esm",
  splitting: true,
  outdir: "dist",
  // Names change with the content, so browsers always fetch new screens after an update.
  entryNames: "app-[hash]",
  metafile: true,
  chunkNames: "chunks/[name]-[hash]",
  minify: !dev,
  sourcemap: dev,
  target: ["es2022"],
  loader: { ".css": "css" },
  external: ["fonts/*", "*.woff2"],
  legalComments: "linked",
  logLevel: "info",
});

// Each part gets its own copy of the one style sheet, which nothing loads: leave those out of the App.
for (const f of readdirSync("dist/chunks")) if (f.endsWith(".css")) rmSync(`dist/chunks/${f}`);

// The PDF reader's helper runs separately.
cpSync("node_modules/pdfjs-dist/build/pdf.worker.min.mjs", "dist/pdf.worker.min.mjs");

// The offline map in Photos (made by tools/make-map.mjs).
cpSync("src/map", "dist/map", { recursive: true });

// Fonts, bundled so nothing loads from the internet.
const fonts = [
  ["@fontsource/inter", ["inter-latin-400-normal", "inter-latin-500-normal", "inter-latin-600-normal", "inter-latin-ext-400-normal", "inter-latin-ext-500-normal", "inter-latin-ext-600-normal", "inter-cyrillic-400-normal", "inter-cyrillic-500-normal", "inter-cyrillic-600-normal"]],
  ["@fontsource/jetbrains-mono", ["jetbrains-mono-latin-400-normal", "jetbrains-mono-latin-600-normal"]],
  ["@fontsource/ibm-plex-sans-arabic", ["ibm-plex-sans-arabic-arabic-400-normal", "ibm-plex-sans-arabic-arabic-500-normal", "ibm-plex-sans-arabic-arabic-600-normal"]],
];
for (const [pkg, files] of fonts) for (const f of files) cpSync(`node_modules/${pkg}/files/${f}.woff2`, `dist/fonts/${f}.woff2`);
cpSync("node_modules/@fontsource/inter/LICENSE", "dist/fonts/LICENSE-Inter.txt");

// The page points to this build's own file names.
const out = Object.keys(built.metafile.outputs).map((f) => f.replace(/^dist\//, ""));
const js = out.find((f) => /^app-[A-Z0-9]+\.js$/.test(f));
const css = out.find((f) => /^app-[A-Z0-9]+\.css$/.test(f));
if (!js || !css) throw new Error("app files not found in the build");
const html = readFileSync("src/index.html", "utf8")
  .replace("__VERSION__", /^version = "([^"]+)"/m.exec(readFileSync("../server/Cargo.toml", "utf8"))[1])
  .replace('href="app.css"', `href="${css}"`)
  .replace('src="app.js"', `src="${js}"`);
writeFileSync("dist/index.html", html);
cpSync("src/favicon.svg", "dist/favicon.svg");
console.log("built");
