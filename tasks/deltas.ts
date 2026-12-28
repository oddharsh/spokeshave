// Use the site's wire format and dictionary names. Compare every reference
// delta to the same logical target and *full* dictionary digest.
import { createHash } from "node:crypto";
import {
  readFileSync,
  readdirSync,
  mkdirSync,
  writeFileSync,
  existsSync,
} from "node:fs";
import { join } from "node:path";
import { dictionaries } from "./dictionaries.ts";
import {
  cachedDelta,
  combineDeltas,
  deltaPath,
  trainDelta,
  verifyDelta,
} from "./delta-cache.ts";
const site = process.env.SITE;
const [root, cache, mode, ...sources] = process.argv.slice(2);
if (
  !site ||
  !root ||
  !cache ||
  (mode === "combine"
    ? sources.length < 2
    : mode === "resume"
      ? sources.length !== 1 || !sources[0]
      : sources.length > 0 || (mode !== "train" && mode !== "check"))
)
  throw new Error(
    "usage: SITE=... bun tasks/deltas.ts candidate-public cache train|check|resume prior-dir|combine dir1 dir2 ...",
  );
const names = await import(join(site, "src/worker/lib/dictionary-names.ts"));
const base = join(site, ".build/public");
const dicts = dictionaries(join(site, "src/dict"), [
  "a-dict",
  "p-dict",
  "f-dict",
]);
// A build that rotates the page-family dictionary writes the fresh dict under
// .build/public/a/, not src/dict/f-dict, until dict:roll commits it.
for (const file of readdirSync(join(base, "a"))) {
  if (!file.endsWith(".dict")) continue;
  const dict = readFileSync(join(base, "a", file));
  dicts.set(createHash("sha256").update(dict).digest("hex"), dict);
}
function assets(dir: string) {
  const byName = new Map<string, string>(),
    byHash = new Map<string, string>();
  for (const file of readdirSync(join(dir, "a"))) {
    const hash8 = names.parseFamilyDictionary(file);
    const asset = hash8
      ? { base: "page-family", hash8, ext: "dict" }
      : names.parseShellAsset(file);
    if (!asset) continue;
    const key = asset.base + "." + asset.ext;
    if (byName.has(key)) throw new Error("ambiguous shell asset " + key);
    byName.set(key, file);
    byHash.set(asset.base + "." + asset.hash8, key);
  }
  return { byName, byHash };
}
const pages = new Map<string, string>();
// Both training runtimes need the same inventory, including dot directories.
for (const path of readdirSync(base, { recursive: true, encoding: "utf8" })) {
  if (!path.endsWith(".html")) continue;
  const slug = names.pageSlug(path);
  if (pages.has(slug)) throw new Error("ambiguous page " + slug);
  pages.set(slug, path);
}
const original = assets(base),
  built = assets(root);
if (mode !== "check") mkdirSync(cache, { recursive: true });
for (const group of ["pd", "ad"]) {
  let count = 0,
    wins = 0,
    before = 0,
    after = 0;
  const files = readdirSync(join(base, group))
    .filter((f) => f.endsWith(".dcz"))
    .sort();
  if (!files.length) throw new Error("empty baseline " + group);
  for (const file of files) {
    const page = group === "pd";
    const id = page ? names.parsePageDelta(file) : names.parseShellDelta(file);
    if (!id) throw new Error(file);
    const { tag } = id;
    const dictionary = dicts.get(tag);
    if (!dictionary) throw new Error("unavailable dictionary " + tag);
    let from: string, to: string, target: string;
    if (page) {
      const path = pages.get(id.slug);
      if (!path) throw new Error("missing page " + file);
      from = to = path;
      target = file;
    } else {
      const key = original.byHash.get(id.base + "." + id.hash8);
      const name = key && built.byName.get(key);
      if (!key || !name) throw new Error("missing asset " + file);
      from = "a/" + original.byName.get(key);
      to = "a/" + name;
      const parsed =
        names.parseShellAsset(name) ??
        (names.parseFamilyDictionary(name)
          ? {
              base: "page-family",
              hash8: names.parseFamilyDictionary(name),
              ext: "dict",
            }
          : null);
      if (!parsed) throw new Error("unparsed shell asset " + name);
      target = names.shellDeltaName(parsed, tag);
    }
    const bytes = readFileSync(join(root, to)),
      job = { bytes, dictionary };
    const ref = readFileSync(join(base, group, file));
    const parse = (raw: Buffer) => {
      const parsed = names.parseDcz(raw);
      if (!parsed || names.tagOfDigest(parsed.digest) !== tag)
        throw new Error("invalid DCZ header " + file);
      return parsed.frame as Buffer;
    };
    verifyDelta(
      { bytes: readFileSync(join(base, from)), dictionary },
      parse(ref),
    );
    const current = readFileSync(join(root, group, target));
    const frame = parse(current);
    const path = deltaPath(cache, job);
    let size = current.length;
    if (mode !== "check") {
      const previous =
        mode === "resume" ? cachedDelta(sources[0]!, job) : undefined;
      if (previous) verifyDelta(job, frame);
      const best =
        mode === "combine"
          ? combineDeltas(job, frame, sources)
          : previous && previous.length <= frame.length
            ? previous
            : trainDelta(
                job,
                frame,
                names.DCZ_ZSTD_LEVEL,
                ref.length - names.DCZ_HEADER_BYTES,
              );
      if (!existsSync(path)) writeFileSync(path, best, { flag: "wx" });
      else if (!best.equals(readFileSync(path)))
        throw new Error("conflicting frames " + file);
      size += best.length - frame.length;
    } else {
      const expected = cachedDelta(cache, job);
      if (!expected || !frame.equals(expected))
        throw new Error("missing or different frame " + file);
    }
    count++;
    before += ref.length;
    after += size;
    if (size < ref.length) wins++;
    else process.exitCode = 1;
    console.log(
      [group, file, target, ref.length, size, ref.length - size].join(","),
    );
  }
  console.error({ group, count, wins, before, after, saved: before - after });
}
