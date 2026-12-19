// Judge one compressor pass. Each file is renamed from STARTS starting
// namings, and each result is compressed once per seeded permutation of its
// one-letter names (permute.ts says why). A file's size for one start is the
// mean over the permutations; two builds are compared on the mean over starts,
// and the spread printed is the standard error of that difference.
//
// Each file goes through renameForBrotli first, as every file the site ships
// does. A pass can save raw bytes and still lose after it: on 2026-12-18
// printing `new X` for `new X()` took 6.9 B off held out's raw output and
// added 35.2 B once renamed.
//
// Held-out files are only ever summed, so nobody tunes against one of them.
// It models size alone: permuted code isn't meant to run, and the custom
// property and class renames are left out (score.ts has those).
//
//   cargo build --release -p shave_ecma_minifier --example minify_ecma
//   bun tasks/js/climb.ts save before.json     then change a pass, rebuild, and
//   bun tasks/js/climb.ts compare before.json
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { permutedSizes } from "./permute.ts";

type Entry = {
  rel: string;
  kind: string;
  source: string;
  parse_module: boolean;
  set: "tuned" | "study" | "heldout";
};
type Row = { rel: string; set: string; raw: number; starts: number[] };

const ROOT = join(import.meta.dir, "../..");
const SHARDS = 8;
// renameForBrotli is a greedy search, and where it ends depends on the names it
// starts from. On 2026-12-18 its result over 16 starting namings had a standard
// deviation of 28.0 B on tuned, 13.5 on study and 18.0 on held out, while the
// permutations alone put about 5 B on a difference. Each start is the same
// program with its names shuffled (shuffleNames), and start 0 is shave's own.
const STARTS = 16;
async function measure(entry: Entry): Promise<Row[]> {
  const result = Bun.spawnSync([
    join(ROOT, "target/release/examples/minify_ecma"),
    join(ROOT, entry.source),
    entry.parse_module ? "module" : "script",
  ]);
  if (result.exitCode === 3) return [];
  if (result.exitCode !== 0) throw new Error(`${entry.rel}: ${result.stderr}`);
  const { renameForBrotli, shuffleNames } = await import("../../src/rename.ts");
  const raw = result.stdout.toString();
  const options = {
    module: entry.parse_module,
    toplevel: entry.parse_module,
    pinAfter: ["--"],
  };
  const starts = Array.from({ length: STARTS }, (_, seed) => {
    const code = renameForBrotli(
      shuffleNames(raw, seed, options),
      options,
    ).code;
    const sizes = permutedSizes(code);
    return sizes.reduce((sum, size) => sum + size, 0) / sizes.length;
  });
  return [{ rel: entry.rel, set: entry.set, raw: raw.length, starts }];
}

const [command, path] = process.argv.slice(2);
if (command === "--shard") {
  const entries: Entry[] = JSON.parse(
    readFileSync(join(ROOT, "tasks/corpus/corpus.json"), "utf8"),
  ).filter((e: Entry) => e.kind === "js");
  const mine = entries.filter((_, i) => i % SHARDS === Number(path));
  await Bun.write(
    Bun.stdout,
    JSON.stringify((await Promise.all(mine.map(measure))).flat()),
  );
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
  // Brotli comes from the runtime, and Bun 1.5.0 swapped its encoder: on
  // 2026-12-18 the same shave output measured 448 B larger on tuned after the
  // upgrade. Baselines name the Bun that measured them.
  const bun = `${Bun.version}+${Bun.revision.slice(0, 9)}`;
  if (command === "save") await Bun.write(path, JSON.stringify({ bun, rows }));
  const saved: { bun?: string; rows?: Row[] } = JSON.parse(
    readFileSync(path, "utf8"),
  );
  if (saved.bun !== bun)
    throw new Error(
      `${path} was measured under Bun ${saved.bun ?? "unrecorded"}, this run under ${bun}; save a new baseline`,
    );
  if (saved.rows?.[0]?.starts?.length !== STARTS)
    throw new Error(
      `${path} predates ${STARTS} starting namings; save a new baseline`,
    );
  const before = saved.rows;
  if (before.length !== rows.length)
    throw new Error(
      `${path} has ${before.length} files, this build took ${rows.length}`,
    );
  const base = new Map(before.map((row) => [row.rel, row]));
  for (const set of ["tuned", "study", "heldout"]) {
    const mine = rows.filter((row) => row.set === set);
    const raw = mine.reduce((n, r) => n + r.raw - base.get(r.rel)!.raw, 0);
    const totals = (rows: Row[]) =>
      Array.from({ length: STARTS }, (_, k) =>
        rows.reduce((n, r) => n + r.starts[k]!, 0),
      );
    const after = totals(mine);
    const prior = totals(mine.map((r) => base.get(r.rel)!));
    const mean = (xs: number[]) => xs.reduce((a, b) => a + b, 0) / xs.length;
    const variance = (xs: number[]) =>
      xs.reduce((n, x) => n + (x - mean(xs)) ** 2, 0) / (xs.length - 1);
    // Starts with one seed aren't paired across builds: a different program
    // shuffles differently, so the two means are compared as independent.
    const difference = mean(after) - mean(prior);
    const error = Math.sqrt((variance(after) + variance(prior)) / STARTS);
    console.log(
      `${set.padEnd(8)} ${mean(after).toFixed(0)} B; raw ${raw}, brotli ${difference.toFixed(1)} ± ${error.toFixed(1)}`,
    );
  }
}
