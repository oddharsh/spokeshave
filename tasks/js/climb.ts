// Judge one compressor pass. Each file is compressed once per seeded
// permutation of its one-letter names (permute.ts says why), and two builds are
// compared permutation by permutation. The spread printed is the standard error
// of the mean difference.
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
import { meanDifference, PERMUTATIONS, permutedSizes } from "./permute.ts";

type Entry = {
  rel: string;
  kind: string;
  source: string;
  parse_module: boolean;
  set: "tuned" | "study" | "heldout";
};
type Row = { rel: string; set: string; raw: number; sizes: number[] };

const ROOT = join(import.meta.dir, "../..");
const SHARDS = 8;
async function measure(entry: Entry): Promise<Row[]> {
  const result = Bun.spawnSync([
    join(ROOT, "target/release/examples/minify_ecma"),
    join(ROOT, entry.source),
    entry.parse_module ? "module" : "script",
  ]);
  if (result.exitCode === 3) return [];
  if (result.exitCode !== 0) throw new Error(`${entry.rel}: ${result.stderr}`);
  const { renameForBrotli } = await import("../../src/rename.ts");
  const raw = result.stdout.toString();
  const code = renameForBrotli(raw, {
    module: entry.parse_module,
    toplevel: entry.parse_module,
    pinAfter: ["--"],
  }).code;
  return [
    {
      rel: entry.rel,
      set: entry.set,
      raw: raw.length,
      sizes: permutedSizes(code),
    },
  ];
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
  const before = saved.rows!;
  if (before.length !== rows.length)
    throw new Error(
      `${path} has ${before.length} files, this build took ${rows.length}`,
    );
  const base = new Map(before.map((row) => [row.rel, row]));
  for (const set of ["tuned", "study", "heldout"]) {
    const mine = rows.filter((row) => row.set === set);
    const raw = mine.reduce((n, r) => n + r.raw - base.get(r.rel)!.raw, 0);
    const sum = (rows: Row[]) =>
      Array.from({ length: PERMUTATIONS }, (_, k) =>
        rows.reduce((n, r) => n + r.sizes[k]!, 0),
      );
    const { mean, error } = meanDifference(
      sum(mine),
      sum(mine.map((r) => base.get(r.rel)!)),
    );
    const total = mine.reduce((n, r) => n + r.sizes[0]!, 0);
    console.log(
      `${set.padEnd(8)} ${total} B; raw ${raw}, brotli ${mean.toFixed(1)} ± ${error.toFixed(1)}`,
    );
  }
}
