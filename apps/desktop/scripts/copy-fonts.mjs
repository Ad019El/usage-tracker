// Copies the Geist variable fonts (SIL OFL 1.1) from the `geist` npm package into the app UI and
// the landing page, so both bundle them locally (no font CDN).
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const pkg = resolve(here, "../node_modules/geist");
const files = [
  ["dist/fonts/geist-sans/Geist-Variable.woff2", "Geist-Variable.woff2"],
  ["dist/fonts/geist-mono/GeistMono-Variable.woff2", "GeistMono-Variable.woff2"],
  ["LICENSE.txt", "OFL-Geist.txt"],
];
for (const dest of [resolve(here, "../ui/public/fonts"), resolve(here, "../../../site/fonts")]) {
  mkdirSync(dest, { recursive: true });
  for (const [src, name] of files) copyFileSync(resolve(pkg, src), resolve(dest, name));
  console.log("fonts ->", dest);
}
