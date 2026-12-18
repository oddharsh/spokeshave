// Judge one compressor pass. Brotli's answer for a single output moves by about
// 100 B over the corpus when local names are only permuted, more than most
// passes save. So each file is compressed once per seeded permutation of its
// one-letter names, and two builds are compared permutation by permutation.
// The spread printed is the standard error of the mean difference.
//
// Held-out files are only ever summed, so nobody tunes against one of them.
// It models size alone: permuted code isn't meant to run, and the site's own
// renaming steps are left out (score.ts has those).
//
//   cargo build --release -p shave_ecma_minifier --example minify_ecma
//   bun tasks/js/climb.ts save before.json     then change a pass, rebuild, and
//   bun tasks/js/climb.ts compare before.json
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { brotliCompressSync, constants } from "node:zlib";

type Entry = {
  rel: string;
  kind: string;
  source: string;
  parse_module: boolean;
  set: "tuned" | "study" | "heldout";
};
type Row = { rel: string; set: string; raw: number; sizes: number[] };

const ROOT = join(import.meta.dir, "../..");
const PERMUTATIONS = 64;
const SHARDS = 8;
const brotli = (text: string) =>
  brotliCompressSync(text, {
    params: {
      [constants.BROTLI_PARAM_QUALITY]: 11,
      [constants.BROTLI_PARAM_SIZE_HINT]: Buffer.byteLength(text),
    },
  }).length;

function seeded(seed: number): () => number {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

// A one-letter word that isn't a property, a string or inside a template. A
// regex is enough here: it applies to both builds alike, and a letter it takes
// from a string moves both by the same amount.
const NAME = /(?<![\w$.\\"'`-])[A-Za-z](?![\w$\\"'`-])/g;

function sizes(code: string): number[] {
  const letters = [...new Set(code.match(NAME))].sort();
  return Array.from({ length: PERMUTATIONS }, (_, k) => {
    const random = seeded(k * 7919);
    const to = [...letters];
    for (let i = k === 0 ? 0 : to.length - 1; i > 0; i--) {
      const j = Math.floor(random() * (i + 1));
      [to[i], to[j]] = [to[j]!, to[i]!];
    }
    const map = new Map(letters.map((letter, i) => [letter, to[i]!]));
    return brotli(code.replace(NAME, (letter) => map.get(letter)!));
  });
}

function measure(entry: Entry): Row[] {
  const result = Bun.spawnSync([
    join(ROOT, "target/release/examples/minify_ecma"),
    join(ROOT, entry.source),
    entry.parse_module ? "module" : "script",
  ]);
  if (result.exitCode === 3) return [];
  if (result.exitCode !== 0) throw new Error(`${entry.rel}: ${result.stderr}`);
  const code = result.stdout.toString();
  return [
    { rel: entry.rel, set: entry.set, raw: code.length, sizes: sizes(code) },
  ];
}

const [command, path] = process.argv.slice(2);
if (command === "--shard") {
  const entries: Entry[] = JSON.parse(
    readFileSync(join(ROOT, "tasks/corpus/corpus.json"), "utf8"),
  ).filter((e: Entry) => e.kind === "js");
  const mine = entries.filter((_, i) => i % SHARDS === Number(path));
  await Bun.write(Bun.stdout, JSON.stringify(mine.flatMap(measure)));
} else {
  if (!path || (command !== "save" && command !== "compare"))
    throw new Error("usage: climb.ts save|compare <file.json>");
  const shards = Array.from({ length: SHARDS }, async (_, i) => {
    const child = Bun.spawn(
      [process.execPath, import.meta.path, "--shard", String(i)],
      { stdout: "pipe", stderr: "inherit" },
    );
    const text = await new Response(child.stdout).text();
    if ((await child.exited) !== 0) throw new Error(`shard ${i} failed`);
    return JSON.parse(text) as Row[];
  });
  const rows = (await Promise.all(shards)).flat();
  if (command === "save") await Bun.write(path, JSON.stringify(rows));
  const before: Row[] = JSON.parse(readFileSync(path, "utf8"));
  if (before.length !== rows.length)
    throw new Error(
      `${path} has ${before.length} files, this build took ${rows.length}`,
    );
  const base = new Map(before.map((row) => [row.rel, row]));
  for (const set of ["tuned", "study", "heldout"]) {
    const mine = rows.filter((row) => row.set === set);
    const raw = mine.reduce((n, r) => n + r.raw - base.get(r.rel)!.raw, 0);
    const deltas = Array.from({ length: PERMUTATIONS }, (_, k) =>
      mine.reduce((n, r) => n + r.sizes[k]! - base.get(r.rel)!.sizes[k]!, 0),
    );
    const mean = deltas.reduce((a, b) => a + b, 0) / PERMUTATIONS;
    const variance =
      deltas.reduce((a, b) => a + (b - mean) ** 2, 0) / (PERMUTATIONS - 1);
    const total = mine.reduce((n, r) => n + r.sizes[0]!, 0);
    console.log(
      `${set.padEnd(8)} ${total} B; raw ${raw}, brotli ${mean.toFixed(1)} ± ${Math.sqrt(variance / PERMUTATIONS).toFixed(1)}`,
    );
  }
}
