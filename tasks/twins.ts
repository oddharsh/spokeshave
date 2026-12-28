// Offline Brotli search and exact-byte cache. Only the built asset determines
// the cache key. Never edit the site tree or bypass a site's hash pipeline.
import { cachedTwin, twinPath, verifyTwin } from "./brotli-cache.ts";
import { join, extname } from "node:path";
import { mkdirSync, readFileSync, writeFileSync, existsSync } from "node:fs";
import { brotliCompressSync, constants as z } from "node:zlib";
import { refinedPrices } from "./js/prices.ts";
import { moveField, type Move } from "../src/transport.ts";
import { createHash } from "node:crypto";
const [root, cache, plans, mode] = process.argv.slice(2);
if (!root || !cache || !plans || mode !== "--photos")
  throw new Error(
    "usage: bun tasks/twins.ts public-dir br-dir moves.json --photos",
  );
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
  if (bytes.length <= 524288) {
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

// In the photo index each value is a record. In a single-photo response
// the root itself is the record. Both are read by key, never by position.
const moves: Record<string, Move> = {};
mkdirSync(cache, { recursive: true });
const files = [
  ...new Bun.Glob("**/*.br").scanSync({ cwd: root, dot: true }),
].sort();
if (!files.length) throw new Error("no Brotli twins");
for (const file of files) {
  const rel = file.slice(0, -3),
    path = join(root, rel);
  const source = readFileSync(path);
  const original = verifyTwin(source, readFileSync(path + ".br"), rel);
  let bytes = source;
  let best = search(source, original, original.length, extname(rel).slice(1));
  const collection = rel === "images/metadata.json";
  if (
    best.length === original.length &&
    (collection || /^images\/meta\/[^/]+\.json$/.test(rel))
  ) {
    const key = createHash("sha256").update(source).digest("hex");
    const text = source.toString();
    for (let to = 0; to < (collection ? 1 : 8); to++) {
      for (let from = 0; from < 32; from++) {
        if (from === to) continue;
        const move = { from, to, collection };
        const candidate = Buffer.from(moveField(text, move));
        const trial = encode(candidate);
        if (trial.length < best.length) {
          bytes = candidate;
          best = trial;
          moves[key] = move;
        }
      }
    }
  }
  const dest = twinPath(cache, bytes);
  verifyTwin(bytes, best, rel);
  if (!existsSync(dest)) writeFileSync(dest, best, { flag: "wx" });
  else if (!cachedTwin(cache, bytes)?.equals(best))
    throw new Error("conflicting streams " + rel);
  console.log(rel, original.length, best.length, best.length - original.length);
}
writeFileSync(plans, JSON.stringify(moves, null, 2) + "\n");
