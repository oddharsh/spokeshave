// How much of spokeshave's real work is parsing? Times renameForBrotli on each
// minified file against the terser parse + scope it spends inside (three
// analyses: one in the search, two in alphaEquivalent), then times
// censusClasses over the site's staged tree as build step 5e calls it.
// `bun share.ts <site checkout> [one minified file]`
import { readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { renameForBrotli } from "../src/rename.ts";
import { censusClasses } from "../src/classes.ts";

const site = resolve(process.argv[2] ?? "../../site");
const only = process.argv[3];
// The terser rename.ts loads, from the root install, so the share is of the same code.
const lib = join(
  dirname(
    fileURLToPath(
      import.meta.resolve(
        "terser",
        pathToFileURL(join(import.meta.dir, "../src/rename.ts")).href,
      ),
    ),
  ),
  "lib",
);
const { parse } = await import(pathToFileURL(join(lib, "parse.js")).href);
type Unit = { name: string; code: string; module: boolean };
const { minified } = JSON.parse(
  readFileSync(join(import.meta.dir, "corpus.json"), "utf8"),
) as Record<string, Unit[]>;

let total = 0,
  parsing = 0;
for (const u of minified) {
  if (only && u.name !== only) continue;
  const t0 = performance.now();
  renameForBrotli(u.code, {
    module: u.module,
    toplevel: u.module,
    pinAfter: ["--"],
  });
  const t1 = performance.now();
  for (let i = 0; i < 3; i++)
    parse(u.code, { module: u.module }).figure_out_scope({ module: u.module });
  const t2 = performance.now();
  total += t1 - t0;
  parsing += t2 - t1;
  console.log(
    `${u.name}: rename ${(t1 - t0).toFixed(0)} ms, 3x terser parse+scope ${(t2 - t1).toFixed(1)} ms`,
  );
}
console.log(
  `renamer: ${(total / 1e3).toFixed(1)} s total, parse+scope ${(parsing / 1e3).toFixed(2)} s (${((100 * parsing) / total).toFixed(2)}%)`,
);
if (only) process.exit(0);

const { censusFile } = await import(`${site}/tools/lib/class-names.ts`);
const B = `${site}/.build`;
const staged = new Map<string, string>();
for (const rel of (readdirSync(B, { recursive: true }) as string[])
  .filter(censusFile)
  .filter((r) => !r.startsWith("worker/"))
  .sort()) {
  const full = `${B}/${rel}`;
  if (statSync(full).isFile()) staged.set(rel, readFileSync(full, "utf8"));
}
for (let i = 0; i < 3; i++) {
  const c0 = performance.now();
  censusClasses(staged, { publicDir: "public" });
  console.log(
    `census run ${i + 1}: ${(performance.now() - c0).toFixed(0)} ms over ${staged.size} files`,
  );
}
