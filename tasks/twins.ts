// Offline Brotli search and exact-byte cache. Only the built asset determines
// the cache key. Never edit the site tree or bypass a site's hash pipeline.
import { cachedTwin, twinPath, verifyTwin } from "./brotli-cache.ts";
import { join, extname } from "node:path";
import { mkdirSync, readFileSync, writeFileSync, existsSync } from "node:fs";
import { brotliCompressSync, constants as z } from "node:zlib";
import { refinedPrices } from "./js/prices.ts";
import type { Entry } from "./oracle/types.ts";
const [manifest, root, cache, mode, ...args] = process.argv.slice(2),
  prior = mode === "resume" ? args.shift() : undefined,
  training = mode === "train" || mode === "resume",
  [scope, price] = args,
  site = process.env.SITE;
if (
  (mode === "resume" && (!prior || prior.startsWith("--"))) ||
  (price !== undefined && (!training || price !== "--price")) ||
  (scope !== undefined && scope !== "--all") ||
  !site ||
  !manifest ||
  !root ||
  !cache ||
  !["train", "resume", "check", "q11"].includes(mode ?? "")
)
  throw new Error(
    "usage: SITE=... bun tasks/twins.ts picks.json public-dir cache-dir train|check|q11|resume prior-dir [--all [--price]]",
  );
const reference = join(site, ".build/public");
const hash = (name: string) => name.replace(/\.[0-9a-f]{8}(?=\.[^.]+$)/, "");
function assets(dir: string) {
  const paths = new Map<string, string>();
  for (const p of new Bun.Glob("a/*").scanSync(dir)) {
    if (!/\.(js|css|svg|json)$/.test(p)) continue;
    if (paths.has(hash(p))) throw new Error("ambiguous asset " + p);
    paths.set(hash(p), p);
  }
  return (rel: string) => {
    if (
      rel.startsWith("/") ||
      rel.split("/").some((v) => !v || v === ".." || v === ".")
    )
      throw new Error("bad path");
    if (!rel.startsWith("a/") && !/\.(js|css)$/.test(rel)) return rel;
    const key = rel.startsWith("a/") ? hash(rel) : "a/" + rel.split("/").pop();
    const asset = paths.get(key);
    if (!asset) throw new Error("missing asset " + rel);
    return asset;
  };
}
const original = assets(reference),
  built = assets(root);
function encode(
  bytes: Buffer,
  win = 24,
  q = 11,
  disable = 0,
  format = 0,
  direct = 0,
  block = 0,
) {
  return brotliCompressSync(bytes, {
    params: {
      [z.BROTLI_PARAM_QUALITY]: q,
      [z.BROTLI_PARAM_LGWIN]: win,
      [z.BROTLI_PARAM_MODE]: format,
      [z.BROTLI_PARAM_NDIRECT]: direct,
      [z.BROTLI_PARAM_LGBLOCK]: block,
      [z.BROTLI_PARAM_DISABLE_LITERAL_CONTEXT_MODELING]: disable,
      [z.BROTLI_PARAM_SIZE_HINT]: bytes.length,
    },
  });
}
function existing(file: string, bytes: Buffer) {
  if (!existsSync(file + ".br")) return encode(bytes);
  return verifyTwin(bytes, readFileSync(file + ".br"), file);
}
function search(bytes: Buffer, base: Buffer, target: number, kind: string) {
  let best = base;
  const tryStream = (b: Buffer) => {
    if (b.length < best.length) best = b;
  };
  const alternate = (binary = "encode", ...args: string[]) => {
    const proc = Bun.spawnSync(
      [join(import.meta.dir, "../target/release/examples/", binary), ...args],
      { stdin: bytes },
    );
    if (!proc.success || !proc.stdout.length)
      throw new Error(proc.stderr.toString() || "encoder failed");
    tryStream(proc.stdout);
  };
  if (best.length >= target || bytes.length > 30000) alternate();
  if (best.length >= target && bytes.length > 1 << 17) {
    for (const block of [16, 17])
      tryStream(encode(bytes, 22, 11, 0, 0, 0, block));
  }
  if (best.length >= target || bytes.length < 4096) {
    for (const w of [16, 14, 12, 10, 13, 15, 11]) {
      for (const [q, d, m] of [
        [11, 0, 0],
        [11, 1, 0],
        [10, 0, 0],
        [11, 0, 2],
        [10, 1, 0],
        [10, 0, 2],
        [11, 1, 2],
      ] as const)
        tryStream(encode(bytes, w, q, d, m));
      if (best.length < target) break;
    }
  }
  if (best.length >= target && bytes.length <= 65520) {
    for (let n = 1; n <= 15 && best.length >= target; n++)
      tryStream(encode(bytes, 16, 11, 0, 0, n));
    if (best.length >= target) alternate("encode", "--direct");
  }
  if (price && bytes.length <= 524288) {
    alternate("shave-price", "--short-distances", "0.8");
    if (best.length >= target && bytes.length <= 65520)
      alternate("shave-price", "--standard", "1.01");
    for (const cost of ["0.8", "0.9", "0.95", "1.05", "1.1", "1.15"])
      alternate("shave-price", "--standard", cost);
    if (kind === "js")
      for (const cost of refinedPrices)
        alternate("shave-price", "--refine", cost);
    // Page URLs can move the best parse between the coarse price steps.
    // Restrict the additional offline encodes to staged HTML.
    if (kind === "html")
      for (const cost of ["1.2", "0.975", "1.025"])
        alternate("shave-price", "--standard", cost);
  }
  return best;
}
if (training) mkdirSync(cache, { recursive: true });
const rows: (Pick<Entry, "kind" | "rel"> & { literal?: boolean })[] = (
  JSON.parse(readFileSync(manifest, "utf8")) as Entry[]
).map(({ rel, kind }) => ({ rel, kind }));
if (scope === "--all") {
  const included = new Set(rows.map((e) => original(e.rel)));
  for (const file of [
    ...new Bun.Glob("**/*.br").scanSync({ cwd: reference, dot: true }),
  ].sort()) {
    const rel = file.slice(0, -3);
    if (!included.has(rel))
      rows.push({
        rel,
        kind: extname(rel).slice(1) + " (extra)",
        literal: true,
      });
  }
}
const totals = new Map<string, number[]>();
for (const { kind, rel, literal } of rows) {
  const from = join(reference, literal ? rel : original(rel)),
    to = join(root, literal ? rel : built(rel));
  const src = readFileSync(from),
    bytes = readFileSync(to);
  const target = (mode === "q11" ? encode(src) : existing(from, src)).length,
    base = existing(to, bytes);
  const path = twinPath(cache, bytes);
  const previous = prior ? cachedTwin(prior, bytes) : undefined;
  const b = training
    ? previous && previous.length <= base.length
      ? previous
      : verifyTwin(bytes, search(bytes, base, target, kind), rel)
    : mode === "q11"
      ? encode(bytes)
      : cachedTwin(cache, bytes);
  if (!b) throw new Error("missing cached twin " + rel);
  if (training) {
    if (!existsSync(path)) writeFileSync(path, b, { flag: "wx" });
    else if (!readFileSync(path).equals(b))
      throw new Error("cache conflict " + rel);
  }
  if (
    mode === "check" &&
    existsSync(from + ".br") &&
    (!existsSync(to + ".br") || !base.equals(b))
  )
    throw new Error("built twin differs from cache " + rel);
  const key = kind + (existsSync(from + ".br") ? "" : " (modeled)");
  const t = totals.get(key) ?? [0, 0, 0, 0, 0, 0];
  const values = [
    1,
    +(b.length < target),
    target,
    base.length,
    b.length,
    +(base.length < target),
  ];
  totals.set(
    key,
    values.map((x, i) => x + t[i]!),
  );
  console.log(
    literal ? rel : original(rel),
    target,
    base.length,
    b.length,
    b.length - target,
  );
  if (b.length >= target) process.exitCode = 1;
}
console.error(
  "files, wins, site, built, selected, built wins",
  Object.fromEntries(totals),
);
