// eval.ts: score shave against the frontier, the smallest rival output that
// passes the same oracle, file by file. Covers CSS, SVG and XML so far; JS has
// its own scorer (tasks/js/climb.ts, tasks/js/score.ts).
//
//   bun tasks/frontier/frontier.ts --check   # the frontier still reproduces
//   bun tasks/eval.ts [kind...]
//
// It builds and runs the driver twice and refuses to score unless both runs
// write the same bytes, then checks every output with its kind's oracle. A
// file shave fails scores as the source itself, so a refusal costs bytes.
// "unverified" is the smallest output, passing or not, from a rival set up to
// keep meaning (the reference engines and the -safe variants): the headroom a
// stronger oracle could open, never a target on its own. Defaults that are
// known to break the site (svgo renaming linked ids) stay out of it.
const SAFE = new Set(["lightningcss", "minify-xml"]);
const safe = (name: string) => SAFE.has(name) || name.endsWith("-safe");
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Frontier } from "./frontier/frontier.ts";
import { brotli } from "./js/permute.ts";
import type { Entry, OracleModule } from "./oracle/types.ts";

const ROOT = join(import.meta.dir, "..");
const KINDS = ["css", "svg", "xml"];
const only = process.argv.slice(2);
const kinds = only.length ? only : KINDS;
for (const kind of kinds)
  if (!KINDS.includes(kind))
    throw new Error(`eval.ts covers ${KINDS.join(", ")}, got ${kind}`);

const sh = (cmd: string[]) => {
  const r = Bun.spawnSync(cmd, { cwd: ROOT, stdout: "pipe", stderr: "pipe" });
  if (r.exitCode !== 0 && !cmd[0]!.endsWith("examples/site"))
    throw new Error(`${cmd.join(" ")}: ${r.stderr.toString().slice(-2000)}`);
};
sh(["cargo", "build", "--release", "-p", "shave", "--example", "site"]);
const corpus = join(ROOT, "tasks/corpus/corpus.json");
const runs = [0, 1].map(() => {
  const dir = mkdtempSync(join(tmpdir(), "shave-eval-"));
  sh([join(ROOT, "target/release/examples/site"), corpus, dir]);
  return dir;
});

const frontier: Frontier = JSON.parse(
  readFileSync(join(import.meta.dir, "frontier/frontier.json"), "utf8"),
);
const entries = (JSON.parse(readFileSync(corpus, "utf8")) as Entry[]).filter(
  (e) => kinds.includes(e.kind),
);
const oracles = new Map<string, OracleModule>();
const read = (path: string) => {
  try {
    return readFileSync(path, "utf8");
  } catch {
    return undefined;
  }
};

type Row = {
  rel: string;
  kind: string;
  ours: number;
  ok: boolean;
  best: number;
  bestBy: string;
  loose: number;
  looseBy: string;
};
const rows: Row[] = [];
for (const entry of entries) {
  const source = readFileSync(join(ROOT, entry.source), "utf8");
  const [first, second] = runs.map((dir) => read(join(dir, entry.rel)));
  if (first !== second)
    throw new Error(`${entry.rel}: two driver runs wrote different bytes`);
  const kindOracle = entry.kind === "svg" ? "xml" : entry.kind;
  const oracle =
    oracles.get(kindOracle) ??
    (await import(`./oracle/${kindOracle}.ts`)).default;
  oracles.set(kindOracle, oracle);
  const ok =
    first !== undefined && (await oracle.check(source, first, entry)).ok;
  const file = frontier.files[entry.rel];
  if (!file)
    throw new Error(
      `${entry.rel}: not in frontier.json; rerun bun tasks/frontier/frontier.ts`,
    );
  const rivals = Object.entries(file.rivals);
  const pick = (list: typeof rivals) =>
    list.reduce((a, b) => (b[1].brotli < a[1].brotli ? b : a), [
      "source",
      { ...file.source, ok: true },
    ] as (typeof rivals)[0]);
  const [bestBy, best] = pick(rivals.filter(([, r]) => r.ok));
  const [looseBy, loose] = pick(
    rivals.filter(([name, r]) => r.raw > 0 && safe(name)),
  );
  rows.push({
    rel: entry.rel,
    kind: entry.kind,
    ours: ok ? brotli(first!) : file.source.brotli,
    ok,
    best: best.brotli,
    bestBy,
    loose: loose.brotli,
    looseBy,
  });
}

const sum = (list: Row[], key: "ours" | "best" | "loose") =>
  list.reduce((s, r) => s + r[key], 0);
console.log(
  "kind  files  oracle  brotli ours  frontier  gap  behind on  unverified  gap",
);
for (const kind of kinds) {
  const list = rows.filter((r) => r.kind === kind);
  const behind = list.filter((r) => r.ours > r.best).length;
  console.log(
    [
      kind.padEnd(4),
      String(list.length).padStart(5),
      `${list.filter((r) => r.ok).length}/${list.length}`.padStart(7),
      String(sum(list, "ours")).padStart(12),
      String(sum(list, "best")).padStart(9),
      String(sum(list, "ours") - sum(list, "best")).padStart(4),
      String(behind).padStart(10),
      String(sum(list, "loose")).padStart(11),
      String(sum(list, "ours") - sum(list, "loose")).padStart(4),
    ].join(" "),
  );
}
const worst = rows
  .filter((r) => r.ours > r.best || r.ours > r.loose)
  .sort((a, b) => b.ours - b.loose - (a.ours - a.loose))
  .slice(0, 12);
if (worst.length) {
  console.log("\nfiles behind a rival (gap to frontier, gap to unverified):");
  for (const r of worst)
    console.log(
      `  ${r.kind} ${r.rel}: ${r.ours - r.best} vs ${r.bestBy}, ${r.ours - r.loose} vs ${r.looseBy}`,
    );
}
