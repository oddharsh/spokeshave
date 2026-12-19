// Score minifiers on what reaches the wire. The site doesn't ship minifier
// output: it renames bindings for brotli, then custom properties (build step
// 5c) and class names (5e) across the whole tree. Comparing raw output with
// shipped files charges those three steps to the compressor.
//
//   bun tasks/freeze.ts --check
//   SITE=<site built at the lock's site_commit> bun tasks/js/score.ts [swc-next output dir]
//
// It needs the naming steps' inputs, 15 MB that git doesn't hold. From SITE:
//
//   BUILD_CACHE=0 SHAVE_DUMP=<this repo>/tasks/corpus/names \
//     bun --preload <this repo>/tasks/names/dump-preload.ts tools/build.ts
//
// For swc-next, run the Rust bench first, with top-level mangling on for the
// same files as every other engine:
//
//   jq '[.[]|select(.kind=="js")|.module=.parse_module]' tasks/corpus/corpus.json > bench.json
//   BENCH_ITERS=1 tasks/bench/target/release/js-bench bench.json out   (then pass out/swc-next/full)
//
// `site` replays the site's committed picks and must equal .build/public, which
// is the proof that these steps are the real ones. `source` compares each script
// with itself, and a script that fails it is left out of the totals.
// Held-out inline scripts stop after the binding renamer, since they ship
// inside pages that this doesn't rebuild.
import { existsSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import {
  brotli,
  meanSize,
  PERMUTATIONS,
  STARTS,
  startsDifference,
} from "./permute.ts";

type Entry = {
  rel: string;
  kind: string;
  module: boolean;
  parse_module: boolean;
  source: string;
  set: "tuned" | "study" | "heldout";
};
type Job = { engine: string; entry: Entry };
type Done =
  // `starts` holds the renamed text from each starting naming, and `means`
  // its mean size over the permutations. Start 0 is the engine's own naming,
  // and `site` and `source` have only that one.
  | {
      engine: string;
      rel: string;
      raw: string;
      starts: string[];
      means: number[];
      same: boolean;
    }
  | { engine: string; rel: string; refused: string };

const SITE = resolve(process.env.SITE ?? "");
const JOBS_AT_ONCE = 8;
const JOB_TIMEOUT_MS = 20 * 60_000;
// The oracle stops a run at 500 ms, which a busy machine can hit on a correct
// output. A wrong one doesn't match by being run again.
const ORACLE_TRIES = 3;
const JOB_FLAG = "--job";
const DIR = join(import.meta.dir, "../corpus");
const from = (module: string) => import(join(SITE, module));

async function minified(
  { engine, entry }: Job,
  swcNext: string | undefined,
): Promise<string> {
  const source = readFileSync(entry.source, "utf8");
  const kind = entry.parse_module ? "module" : "script";
  if (engine === "swc-next")
    return readFileSync(join(swcNext!, entry.rel), "utf8");
  if (engine === "shave") {
    const bin = join(
      import.meta.dir,
      "../../target/release/examples/minify_ecma",
    );
    const ran = Bun.spawnSync([bin, entry.source, kind]);
    if (ran.exitCode !== 0) throw new Error(ran.stderr.toString().trim());
    return ran.stdout.toString();
  }
  const { runPipeline } = await import("../../src/index.ts");
  return runPipeline(engine.split(">") as never, source, {
    filename: entry.rel,
    kind,
    toplevel: entry.parse_module,
  });
}

async function work(job: Job, swcNext: string | undefined): Promise<Done> {
  const { engine, entry } = job;
  const { compare } = await import("../../src/oracle.ts");
  const { renameForBrotli, shuffleNames } = await import("../../src/rename.ts");
  const source = readFileSync(entry.source, "utf8");
  const kind = entry.parse_module ? "module" : "script";
  try {
    let raw: string;
    let starts: string[];
    if (engine === "source") {
      // Control: a script whose two runs differ can't judge any minifier.
      raw = source;
      starts = [source];
    } else if (engine === "site") {
      const { readPicks, replayPick } = await from("tools/lib/minify-picks.ts");
      const pick = readPicks(join(SITE, "config/minify-picks.json"))[entry.rel];
      const script = { filename: entry.rel, module: entry.module };
      raw = await replayPick({ ...pick, renames: [] }, source, script);
      // The committed picks are what ships, so the site is one sample.
      starts = [await replayPick(pick, source, script)];
    } else {
      raw = await minified(job, swcNext);
      const options = {
        module: entry.parse_module,
        toplevel: entry.parse_module,
        pinAfter: ["--"],
      };
      starts = Array.from(
        { length: STARTS },
        (_, seed) =>
          renameForBrotli(shuffleNames(raw, seed, options), options).code,
      );
    }
    let same = false;
    for (let tries = 0; tries < ORACLE_TRIES && !same; tries++) {
      const verdict = await compare(
        { code: source, kind },
        { code: starts[0]!, kind },
      );
      same = verdict.kind === "same";
    }
    const means = starts.map(meanSize);
    return { engine, rel: entry.rel, raw, starts, means, same };
  } catch (error) {
    return { engine, rel: entry.rel, refused: String(error).slice(0, 160) };
  }
}

// One process per job. Workers hung the run: the oracle's vm timeout can end a
// worker with no error event, and then its job never answers (2026-12-15).
async function spawnJob(job: Job, swcNext: string | undefined): Promise<Done> {
  const child = Bun.spawn([process.execPath, import.meta.path, JOB_FLAG], {
    stdin: new Blob([JSON.stringify({ job, swcNext })]),
    stdout: "pipe",
    stderr: "pipe",
    timeout: JOB_TIMEOUT_MS,
  });
  const [out, err] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);
  if (child.exitCode !== 0)
    throw new Error(
      `${job.engine} on ${job.entry.rel} ended with ${child.signalCode ?? child.exitCode}: ${err.slice(-300)}`,
    );
  return JSON.parse(out);
}

if (process.argv[2] === JOB_FLAG) {
  // A scored script can reject a promise nobody handles. That is the script
  // running under the oracle, on either side of the comparison.
  process.on("unhandledRejection", () => {});
  const { job, swcNext } = await Bun.stdin.json();
  await Bun.write(Bun.stdout, JSON.stringify(await work(job, swcNext)));
  process.exit(0);
} else {
  if (!process.env.SITE)
    throw new Error("usage: SITE=<site> score.ts [swc-next output dir]");
  const swcNext = process.argv[2] && resolve(process.argv[2]);
  const entries: Entry[] = JSON.parse(
    readFileSync(join(DIR, "corpus.json"), "utf8"),
  ).filter((e: Entry) => e.kind === "js");
  const engines = ["shave", "terser", "swc", "oxc", "oxc>terser", "swc>oxc"];
  if (swcNext) engines.push("swc-next");
  const jobs: Job[] = entries.flatMap((entry) => [
    ...engines.map((engine) => ({ engine, entry })),
    { engine: "source", entry },
    ...(entry.set === "tuned" ? [{ engine: "site", entry }] : []),
  ]);
  // Largest first, so no worker ends on a long one.
  jobs.sort(
    (a, b) => Bun.file(b.entry.source).size - Bun.file(a.entry.source).size,
  );
  const done = new Map<string, Done>();
  const total = jobs.length;
  await Promise.all(
    Array.from({ length: JOBS_AT_ONCE }, async () => {
      for (let job = jobs.shift(); job; job = jobs.shift()) {
        const result = await spawnJob(job, swcNext);
        done.set(`${result.engine} ${result.rel}`, result);
        if (done.size % 50 === 0) console.error(`${done.size}/${total} jobs`);
      }
    }),
  );
  if (done.size !== total) throw new Error(`${done.size} of ${total} jobs ran`);

  // Steps 5c and 5e over the whole staged tree, with one engine's scripts in it.
  const { minifiedScripts } = await from("tools/lib/client-assets.ts");
  const names = await from("tools/lib/mangle-custom-properties.ts");
  const classes = await from("tools/lib/class-names.ts");
  const staged: [string, string][] = JSON.parse(
    readFileSync(join(DIR, "names/staged.json"), "utf8"),
  );
  const classInputs: [string, string][] = JSON.parse(
    readFileSync(join(DIR, "names/classes.json"), "utf8"),
  );
  const shell = new Set<string>(
    JSON.parse(readFileSync(join(DIR, "names/shell.json"), "utf8")),
  );
  const rows: { file: string }[] = minifiedScripts();
  const bannerOf = (text: string) => text.slice(0, text.indexOf("\n") + 1);
  const named = (engine: string, start: number): Map<string, string> => {
    const tree = new Map(staged);
    for (const { file } of rows) {
      const own = done.get(`${engine} ${file}`)!;
      const used = "refused" in own ? done.get(`site ${file}`)! : own;
      if ("refused" in used) throw new Error(`site pick failed on ${file}`);
      const key = `public/${file}`;
      const before = tree.get(key);
      if (before === undefined) throw new Error(`${key} is not in staged.json`);
      tree.set(key, bannerOf(before) + (used.starts[start] ?? used.starts[0]!));
    }
    names.assertNoDynamicPropertyNames(tree);
    const pruned = names.pruneUnread(tree, (f: string) => f.endsWith(".css"));
    const map = names.planNames(pruned.files, shell);
    const after = new Map<string, string>();
    for (const [rel, text] of pruned.files)
      after.set(rel, names.applyMangle(text, map));
    // 5e also reads JSON and SVG, which 5c never touches.
    const tree5e = new Map(
      classInputs.map(([rel, text]) => [rel, after.get(rel) ?? text]),
    );
    const out = classes.planRename(tree5e, shell).after;
    return new Map(
      rows.map(({ file }) => {
        const text: string = out.get(`public/${file}`);
        return [file, text.slice(bannerOf(text).length)];
      }),
    );
  };
  // One tree per start, since 5c and 5e plan names over every file at once.
  const startsOf = (engine: string) => (engine === "site" ? 1 : STARTS);
  const shipped = new Map(
    [...engines, "site"].map((e) => [
      e,
      Array.from({ length: startsOf(e) }, (_, k) => named(e, k)),
    ]),
  );

  // Step 6 later points these at /a/<name>.<hash>.<ext> and drops any ?v=.
  // Undo that, so what's left to compare is the steps above.
  const unhashed = (text: string) =>
    text
      .replace(/\/a\/([\w./-]+?)\.[0-9a-f]{8}\.(js|css)/g, "/$1.$2")
      .replace(/(\.(?:js|css))\?v=\d+/g, "$1");
  let exact = 0;
  for (const { file } of rows) {
    const path = join(SITE, ".build/public", file);
    const text = existsSync(path) ? readFileSync(path, "utf8") : "";
    const replay = shipped.get("site")![0]!.get(file);
    if (unhashed(text.slice(bannerOf(text).length)) === unhashed(replay!))
      exact++;
    else console.log(`site replay differs from .build: ${file}`);
  }
  console.log(
    `site replay: ${exact}/${rows.length} files equal .build/public\n`,
  );
  if (exact !== rows.length)
    throw new Error(
      "the replay isn't what the site ships, so the totals mean nothing; is SITE built at the locked commit?",
    );

  for (const set of ["tuned", "study", "heldout"] as const) {
    const all = set === "tuned" ? [...engines, "site"] : engines;
    const mine = entries.filter((e) => e.set === set);
    const steady = (e: Entry) => {
      const r = done.get(`source ${e.rel}`)!;
      return !("refused" in r) && r.same;
    };
    for (const e of mine)
      if (!steady(e)) console.log(`unsteady ${e.rel}: differs from itself`);
    for (const e of mine.filter(steady))
      for (const engine of all) {
        const r = done.get(`${engine} ${e.rel}`)!;
        if ("refused" in r)
          console.log(`refused ${engine} ${e.rel}: ${r.refused}`);
        else if (!r.same)
          console.log(`oracle ${engine} ${e.rel}: not the same`);
      }
    // Sum only files every engine took and the oracle passed, so totals compare.
    const common = mine.filter(steady).filter((e) =>
      all.every((engine) => {
        const r = done.get(`${engine} ${e.rel}`)!;
        return !("refused" in r) && r.same;
      }),
    );
    console.log(`\n${set}: ${common.length} of ${mine.length} files in common`);
    const stages = ["raw", "renamed", ...(set === "tuned" ? ["shipped"] : [])];
    const size = (engine: string, rel: string, stage: string) => {
      if (stage === "shipped")
        return brotli(shipped.get(engine)![0]!.get(rel)!);
      const r = done.get(`${engine} ${rel}`)! as {
        raw: string;
        starts: string[];
      };
      return brotli(stage === "raw" ? r.raw : r.starts[0]!);
    };
    console.log(
      ["engine".padEnd(12), ...stages.map((s) => s.padStart(9))].join(""),
    );
    const last = stages.at(-1)!;
    const table = new Map(
      all.map((engine) => [
        engine,
        common.map((e) => size(engine, e.rel, last)),
      ]),
    );
    const add = (xs: number[]) => xs.reduce((a, b) => a + b, 0);
    for (const engine of all)
      console.log(
        engine.padEnd(12) +
          stages
            .map((s) =>
              String(add(common.map((e) => size(engine, e.rel, s)))).padStart(
                9,
              ),
            )
            .join(""),
      );
    const best = (names: string[]) =>
      add(
        common.map((_, i) => Math.min(...names.map((n) => table.get(n)![i]!))),
      );
    const rivals = engines.filter((e) => e !== "shave");
    const wins = common.filter(
      (_, i) =>
        table.get("shave")![i]! <
        Math.min(...rivals.map((n) => table.get(n)![i]!)),
    ).length;
    console.log(
      `best of rivals per file ${best(rivals)}; with shave added ${best(engines)}; shave alone is smallest on ${wins}`,
    );
    const worst = common
      .map((e, i) => ({
        rel: e.rel,
        gap:
          table.get("shave")![i]! -
          Math.min(...rivals.map((n) => table.get(n)![i]!)),
      }))
      .sort((a, b) => b.gap - a.gap);
    console.log(
      `largest gaps: ${worst
        .slice(0, 8)
        .map((w) => `${w.rel} +${w.gap}`)
        .join(", ")}`,
    );
    // The totals above are one sample each: one naming from the renamer, one
    // brotli run. Rank shave against each rival the way climb.ts judges a
    // step, by the mean over starts of each start's total, every file's size
    // averaged over the permutations.
    const averaged = (engine: string, rel: string, start: number) =>
      last === "shipped"
        ? meanSize(shipped.get(engine)![start]!.get(rel)!)
        : (done.get(`${engine} ${rel}`)! as { means: number[] }).means[start]!;
    const totals = (engine: string) =>
      Array.from({ length: startsOf(engine) }, (_, k) =>
        common.reduce((sum, e) => sum + averaged(engine, e.rel, k), 0),
      );
    const ours = totals("shave");
    const versus = all
      .filter((engine) => engine !== "shave")
      .map((rival) => {
        const { mean, error } = startsDifference(ours, totals(rival));
        return `${rival} ${mean > 0 ? "+" : ""}${mean.toFixed(0)} ± ${error.toFixed(0)}`;
      });
    console.log(
      `shave ${last} minus each, mean of ${STARTS} starts of ${PERMUTATIONS} permutations: ${versus.join(", ")}\n`,
    );
  }
}
