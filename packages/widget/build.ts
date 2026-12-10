// Bundles the widget into one script and puts a copy where the server serves
// static files from.
import { build } from "esbuild";
import { copyFile, mkdir, stat } from "node:fs/promises";
import { fileURLToPath } from "node:url";

const here = (p: string) => fileURLToPath(new URL(p, import.meta.url));
const out = here("./dist/embed.js");

await build({
  entryPoints: [here("./src/embed.ts")],
  outfile: out,
  bundle: true,
  minify: true,
  format: "iife",
  target: "es2020",
  legalComments: "none",
});

await mkdir(here("../../apps/server/public"), { recursive: true });
await copyFile(out, here("../../apps/server/public/embed.js"));
console.log(`embed.js ${((await stat(out)).size / 1024).toFixed(1)} kB`);
