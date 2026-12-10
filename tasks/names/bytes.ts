// Brotli q11 bytes, per kind, for the files a shave run placed into the staged
// tree: shave's minified output after the names phase, against the site's own
// staged copy after the same renamer (byte-identical to build.ts step 5c, per
// tasks/names/diff.ts). Both sides are measured before the site's class-name
// step 5e, which shave doesn't do yet.
//
//   bun tasks/names/bytes.ts <manifest.json> <shave-out-dir> <dump-dir>
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { brotliCompressSync, constants } from "node:zlib";

const [manifestPath, outDir, dumpDir] = process.argv.slice(2);
if (!dumpDir)
  throw new Error(
    "usage: bun tasks/names/bytes.ts <manifest.json> <shave-out-dir> <dump-dir>",
  );
const ROOT = new URL("../..", import.meta.url).pathname;

const brotli = (text: string) => {
  const bytes = Buffer.from(text);
  return brotliCompressSync(bytes, {
    params: {
      [constants.BROTLI_PARAM_QUALITY]: 11,
      [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length,
    },
  }).length;
};

// The site's side: run the Rust port of step 5c on the dumped tree, which the
// differential holds equal to the TS.
const run = Bun.spawnSync([
  join(ROOT, "target/release/examples/custom_properties"),
  join(dumpDir, "staged.json"),
  join(dumpDir, "shell.json"),
  "80",
]);
if (run.exitCode !== 0) throw new Error(run.stderr.toString());
const siteChanged = new Map<string, string>(
  JSON.parse(run.stdout.toString()).files,
);
const staged = new Map<string, string>(
  JSON.parse(readFileSync(join(dumpDir, "staged.json"), "utf8")),
);
// The deploy banner (`/*! minified at deploy ... */`) is the build's, not the
// minifier's, so it comes off the site's side, as in tasks/oracle/css.ts.
const BANNER = /^\/\*! minified at deploy[^*]*\*\/\n/;
const site = (rel: string) =>
  (siteChanged.get(rel) ?? staged.get(rel))?.replace(BANNER, "");

const manifest: { rel: string; kind: string }[] = JSON.parse(
  readFileSync(manifestPath, "utf8"),
);
const totals = new Map<
  string,
  { files: number; site: number; shave: number }
>();
const rows: [string, number, number][] = [];
for (const { rel, kind } of manifest) {
  if (kind !== "css") continue;
  const ours = readFileSync(join(outDir, rel), "utf8");
  const theirs = site(`public/${rel}`);
  if (theirs === undefined) continue;
  const a = brotli(theirs),
    b = brotli(ours);
  const t = totals.get(kind) ?? { files: 0, site: 0, shave: 0 };
  (t.files++, (t.site += a), (t.shave += b));
  totals.set(kind, t);
  rows.push([rel, a, b]);
}
for (const [rel, a, b] of rows)
  console.log(
    `  ${rel.padEnd(16)} site ${String(a).padStart(6)}  shave ${String(b).padStart(6)}  ${b - a >= 0 ? "+" : ""}${b - a}`,
  );
for (const [kind, t] of totals)
  console.log(
    `${kind}: ${t.files} files, site ${t.site} B, shave ${t.shave} B, ${t.shave - t.site >= 0 ? "+" : ""}${t.shave - t.site} B brotli q11`,
  );
