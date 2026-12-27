// Rank combinations before paying for a site rebuild. Never write projected
// URLs into a build. The real site must still resolve and hash every import.
import { readFileSync, readdirSync } from "node:fs";
import { dictionaries } from "../dictionaries.ts";
import { join } from "node:path";
import { constants as c, zstdCompressSync } from "node:zlib";

const [root, trial, report, parent, ...children] = process.argv.slice(2);
const site = process.env.SITE;
if (
  !site ||
  !root ||
  !trial ||
  !report ||
  !parent ||
  !children.length ||
  children.length > 6 ||
  new Set([parent, ...children]).size !== children.length + 1
)
  throw Error(
    "SITE=... bun tasks/js/importers.ts current-public trial-public deltas.csv parent.js child.js ... (up to six children)",
  );
const { hash8 } = await import(join(site, "tools/lib/page-family.ts"));
const {
  parsePageDelta,
  parseShellAsset,
  pageSlug,
  DCZ_HEADER_BYTES,
  DCZ_ZSTD_LEVEL,
} = await import(join(site, "src/worker/lib/dictionary-names.ts"));
function asset(dir: string, logical: string) {
  const files = readdirSync(join(dir, "a")).filter((f) => {
    const id = parseShellAsset(f);
    return id && id.base + "." + id.ext === logical;
  });
  if (files.length !== 1) throw Error("expected one asset for " + logical);
  const file = files[0]!;
  const bytes = readFileSync(join(dir, "a", file));
  if (hash8(bytes) !== parseShellAsset(file).hash8)
    throw Error("unexpected digest for " + file);
  return { url: "/a/" + file, text: bytes.toString() };
}
const importer = asset(root, parent);
const changes = children.map((child) => {
  const from = asset(root, child).url,
    to = asset(trial, child).url;
  if (!importer.text.includes(from) || from === to)
    throw Error("expected a changed direct import of " + child);
  return { child, from, to };
});
function project(selected: typeof changes) {
  return selected.reduce(
    (text, { from, to }) => text.replaceAll(from, to),
    importer.text,
  );
}
if (project(changes) !== asset(trial, parent).text)
  throw Error("trial importer differs outside the selected URLs");
const pages = new Map<string, string>();
for (const path of new Bun.Glob("**/*.html").scanSync({
  cwd: root,
  dot: true,
})) {
  const text = readFileSync(join(root, path), "utf8");
  if (text.includes(importer.url)) pages.set(pageSlug(path), text);
}
const dicts = dictionaries(join(site, "src/dict"), ["p-dict"]);
// Sample misses and fragile wins. Very small updates in this corpus
// mostly encode a single deletion and need a separate full-build check.
const tests = [];
for (const line of readFileSync(report, "utf8").trim().split("\n")) {
  const [group, file, , before, , saved] = line.split(",");
  if (group === "ad") continue;
  if (
    group !== "pd" ||
    !Number.isInteger(Number(before)) ||
    !Number.isInteger(Number(saved))
  ) {
    throw Error("expected headerless tasks/deltas.ts output");
  }
  if (Number(before) <= 80 || Number(saved) > 3) continue;
  const id = parsePageDelta(file);
  if (!id) throw Error("invalid delta row " + line);
  const page = pages.get(id.slug),
    dictionary = dicts.get(id.tag);
  if (page && dictionary)
    tests.push({ page, dictionary, goal: Number(before) - DCZ_HEADER_BYTES });
}
if (!tests.length) throw Error("no matching per-page dictionaries");
const scores = [];
const oldHash = hash8(Buffer.from(importer.text));
for (let mask = 0; mask < 1 << changes.length; mask++) {
  const selected = changes.filter((_, i) => mask & (1 << i));
  const text = project(selected);
  const digest = hash8(Buffer.from(text));
  const url = importer.url.replace("." + oldHash + ".", "." + digest + ".");
  let wins = 0,
    saved = 0;
  for (const { page, dictionary, goal } of tests) {
    const bytes = Buffer.from(page.replaceAll(importer.url, url));
    const best = Math.min(
      ...[3, 4, 5].map(
        (n) =>
          zstdCompressSync(bytes, {
            dictionary,
            params: {
              [c.ZSTD_c_compressionLevel]: DCZ_ZSTD_LEVEL,
              [c.ZSTD_c_contentSizeFlag]: 0,
              [c.ZSTD_c_strategy]: 9,
              [c.ZSTD_c_minMatch]: n,
              [c.ZSTD_c_targetLength]: 1024,
            },
          }).length,
      ),
    );
    if (best < goal) wins++;
    saved += goal - best;
  }
  scores.push({ children: selected.map((x) => x.child), url, wins, saved });
}
console.log(
  JSON.stringify(
    {
      sample: tests.length,
      scores: scores.sort((a, b) => b.wins - a.wins || b.saved - a.saved),
    },
    null,
    2,
  ),
);
