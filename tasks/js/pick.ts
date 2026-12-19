// Search each script for the compressor variant whose output brotli likes
// best, then judge the picks the way climb.ts judges a pass.
//
// A variant turns passes off (compress::Choices::from_variant reads its bits).
// Each pass saves bytes over the corpus but can cost brotli on one file, and
// the site's build could run this same search on every file it ships, so a
// per-file pick is legitimate. What isn't: tuning the search on held-out, or
// keeping held-out picks. So `search` runs on tuned and study and prints
// per-file rows, and `sum` runs on held-out, prints only the set's total, and
// keeps nothing. docs/architecture/shave-picks.md has the numbers.
//
// The search scores a candidate by renaming it from SEARCH_STARTS shuffled
// namings, with seeds climb.ts never uses, so a variant that won only through
// lucky names in the search doesn't carry that luck into the judgment.
//
//   cargo build --release -p shave_ecma_minifier --example minify_ecma
//   bun tasks/js/pick.ts search before.json tuned study [--write]
//   bun tasks/js/pick.ts sum before.json heldout
//
// before.json is a climb.ts baseline of main (`climb.ts save`). --write puts
// the tuned files' picks in tasks/corpus/corpus.json, where the driver and
// compress.ts replay them, and drops every other pick there.
import { readFileSync, writeFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { join } from "node:path";
import { compare } from "../../src/oracle.ts";
import { STARTS, startsDifference } from "./permute.ts";

type Set = "tuned" | "study" | "heldout";
type Entry = {
  rel: string;
  kind: string;
  source: string;
  module?: boolean;
  parse_module: boolean;
  set: Set;
  pick?: { variant: number };
};
type Row = { rel: string; set: string; raw: number; starts: number[] };
export type Job =
  | { kind: "score"; code: string; module: boolean; seed: number }
  | { kind: "climb"; code: string; module: boolean };

const ROOT = join(import.meta.dir, "../..");
// All 16 variants and 4 search starts, any score below the default's: the
// best of 6 settings tried on tuned and study (shave-picks.md has the table).
const VARIANTS = Array.from({ length: 16 }, (_, variant) => variant);
const SEARCH_STARTS = 4;
const SEARCH_SEED = 1000;

function minify(entry: Entry, variant: number): string | null {
  const result = Bun.spawnSync([
    join(ROOT, "target/release/examples/minify_ecma"),
    join(ROOT, entry.source),
    entry.parse_module ? "module" : "script",
    String(variant),
  ]);
  if (result.exitCode === 3) return null;
  if (result.exitCode !== 0) throw new Error(`${entry.rel}: ${result.stderr}`);
  return result.stdout.toString();
}

// One Worker per core runs the renames, which are nearly all of the time.
function pool() {
  const workers = Array.from(
    { length: availableParallelism() },
    () => new Worker(join(import.meta.dir, "pick-worker.ts")),
  );
  const queue: { job: Job; done: (x: number | number[]) => void }[] = [];
  const idle = [...workers];
  const pump = () => {
    while (idle.length && queue.length) {
      const worker = idle.pop()!;
      const { job, done } = queue.shift()!;
      worker.onmessage = (event) => {
        idle.push(worker);
        done(event.data);
        pump();
      };
      worker.postMessage(job);
    }
  };
  return {
    run: <T extends number | number[]>(job: Job) =>
      new Promise<T>((resolve) => {
        queue.push({ job, done: resolve as (x: number | number[]) => void });
        pump();
      }),
    close: () => workers.forEach((w) => w.terminate()),
  };
}

const [command, baselinePath, ...sets] = process.argv.slice(2);
const write = sets.includes("--write");
if (write) sets.splice(sets.indexOf("--write"), 1);
if (
  !baselinePath ||
  !sets.length ||
  !(
    (command === "search" &&
      sets.every((s) => s === "tuned" || s === "study")) ||
    (command === "sum" && sets.length === 1 && sets[0] === "heldout")
  )
)
  throw new Error(
    "usage: pick.ts search <baseline.json> tuned|study... [--write] | pick.ts sum <baseline.json> heldout",
  );
if (write && !sets.includes("tuned"))
  throw new Error("--write keeps tuned picks; search tuned to write them");

const bun = `${Bun.version}+${Bun.revision.slice(0, 9)}`;
const saved: { bun: string; rows: Row[] } = JSON.parse(
  readFileSync(baselinePath, "utf8"),
);
if (saved.bun !== bun)
  throw new Error(`${baselinePath} was measured under Bun ${saved.bun}`);
const base = new Map(saved.rows.map((row) => [row.rel, row]));
const MANIFEST = join(ROOT, "tasks/corpus/corpus.json");
const manifest: Entry[] = JSON.parse(readFileSync(MANIFEST, "utf8"));
const entries = manifest.filter((e) => e.kind === "js" && sets.includes(e.set));

const workers = pool();
// The vm oracle hung when several files ran it at once (2026-12-19), so the
// checks take turns.
let oracleTurn = Promise.resolve();
const behavesTheSame = (
  source: string,
  code: string,
  kind: "module" | "script",
) => {
  const verdict = oracleTurn.then(() =>
    compare({ code: source, kind }, { code, kind }),
  );
  oracleTurn = verdict.then(() => undefined);
  return verdict.then((v) => v.kind === "same");
};
const started = performance.now();
const searched = await Promise.all(
  entries.map(async (entry) => {
    // The search and climb.ts parse as parse_module says, and the driver as
    // module says. Where they differ (7 tuned scripts the site loads as
    // modules with no import or export), the driver would replay a variant
    // nobody measured, so the file keeps the default.
    if (entry.module !== undefined && entry.module !== entry.parse_module) {
      const code = minify(entry, 0);
      if (code === null) return null;
      const fallback = { code, variant: 0, score: 0 };
      return { entry, pick: fallback, fallback, refused: false };
    }
    const outputs = new Map<string, number>();
    for (const variant of VARIANTS) {
      const code = minify(entry, variant);
      if (code === null) return null;
      if (!outputs.has(code)) outputs.set(code, variant);
    }
    const scored = await Promise.all(
      [...outputs].map(async ([code, variant]) => {
        const sizes = await Promise.all(
          Array.from({ length: SEARCH_STARTS }, (_, j) =>
            workers.run<number>({
              kind: "score",
              code,
              module: entry.parse_module,
              seed: SEARCH_SEED + j,
            }),
          ),
        );
        return {
          code,
          variant,
          score: sizes.reduce((a, b) => a + b, 0) / sizes.length,
        };
      }),
    );
    const fallback = scored.find((c) => c.variant === 0)!;
    const best = scored.reduce((a, b) => (b.score < a.score ? b : a));
    if (best.score >= fallback.score)
      return { entry, pick: fallback, fallback, refused: false };
    // A variant only turns passes off, but it still has to behave the same as
    // the source under the vm oracle before it can replace the default.
    const kind = entry.parse_module ? "module" : "script";
    const source = readFileSync(join(ROOT, entry.source), "utf8");
    if (!(await behavesTheSame(source, best.code, kind)))
      return { entry, pick: fallback, fallback, refused: true };
    return { entry, pick: best, fallback, refused: false };
  }),
);
const searchSeconds = (performance.now() - started) / 1000;

// Judge as climb.ts does. A file left on the default prints what main printed
// (checked byte for byte against main's driver), so its baseline row stands.
const rows: Row[] = await Promise.all(
  searched
    .filter((s) => s !== null)
    .map(async ({ entry, pick }) => {
      const row = base.get(entry.rel);
      if (!row) throw new Error(`${entry.rel} isn't in ${baselinePath}`);
      if (pick.variant === 0) return row;
      const starts = await workers.run<number[]>({
        kind: "climb",
        code: pick.code,
        module: entry.parse_module,
      });
      return { ...row, raw: pick.code.length, starts };
    }),
);
workers.close();

const totals = (rows: Row[]) =>
  Array.from({ length: STARTS }, (_, k) =>
    rows.reduce((n, r) => n + r.starts[k]!, 0),
  );
for (const set of sets) {
  const mine = rows.filter((r) => r.set === set);
  const before = mine.map((r) => base.get(r.rel)!);
  const after = totals(mine);
  const { mean, error } = startsDifference(after, totals(before));
  const total = after.reduce((s, x) => s + x, 0) / STARTS;
  const raw = mine.reduce((n, r, i) => n + r.raw - before[i]!.raw, 0);
  const picked = searched.filter(
    (s) => s && s.entry.set === set && s.pick.variant !== 0,
  ).length;
  const refused = searched.filter(
    (s) => s && s.entry.set === set && s.refused,
  ).length;
  console.log(
    `${set.padEnd(8)} ${total.toFixed(0)} B; raw ${raw}, brotli ${mean.toFixed(1)} ± ${error.toFixed(1)}; ${picked}/${mine.length} files picked, ${refused} refused by the vm oracle`,
  );
  if (set === "heldout") continue;
  for (const s of searched) {
    if (!s || s.entry.set !== set || s.pick.variant === 0) continue;
    const row = rows.find((r) => r.rel === s.entry.rel)!;
    const delta = startsDifference(row.starts, base.get(row.rel)!.starts);
    console.log(
      `  ${s.entry.rel.padEnd(24)} variant ${s.pick.variant}: search ${(s.pick.score - s.fallback.score).toFixed(1)}, judged ${delta.mean.toFixed(1)} ± ${delta.error.toFixed(1)}`,
    );
  }
}
console.log(
  `search ${searchSeconds.toFixed(1)} s wall on ${availableParallelism()} workers`,
);

if (write) {
  const picks = new Map(
    searched
      .filter((s) => s && s.entry.set === "tuned" && s.pick.variant !== 0)
      .map((s) => [s!.entry.rel, s!.pick.variant]),
  );
  for (const entry of manifest) {
    delete entry.pick;
    const variant = picks.get(entry.rel);
    if (variant !== undefined) entry.pick = { variant };
  }
  // freeze.ts's format, so a refreeze diff shows only what changed.
  writeFileSync(MANIFEST, JSON.stringify(manifest, null, 1));
  console.log(`wrote ${picks.size} tuned picks to ${MANIFEST}`);
}
