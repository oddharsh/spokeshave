// Differential oracle for shave_names' custom-property renamer.
//
// reference: the site's tools/lib/mangle-custom-properties.ts, driven through
// the same sequence as build.ts step 5c (refuse dynamic names, prune, check the
// dangling set, plan, apply, assertIntegrity). It is read at SITE_COMMIT, never
// from a working tree, so a failing run replays against the same reference. On
// 2026-12-07 the default pointed at a site worktree that lacked gotcha 135's
// boundary, so a fixed port read as broken. The module imports nothing, so the
// one file at that commit is the whole reference. Bump the pin when the site
// changes the module, and point SITE_COMMIT at an older commit for a control.
// candidate: crates/shave_names/examples/custom_properties.rs.
//
// Inputs: the real staged tree from dump-preload.ts, then N seeded variants
// (a random subset of files, and a random shell set) so the two sides also
// agree on trees the site never built. Each run must produce the same map in
// the same order, the same dropped list, and byte-identical changed files, or
// the same refusal.
//
// Controls, which must FAIL the comparison: a candidate output with one map
// entry swapped, one with a byte flipped in a changed file, and an input with
// a planted `setProperty(name, ...)` that both sides must refuse.
//
//   bun tasks/names/diff.ts <dump-dir> [variants=200] [seed=1]
import { readFileSync, writeFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const SITE = process.env.SITE ?? "/Users/aadharsh/noodling/site";
// oddharsh/site#2120's head, the first commit with the token boundary.
const SITE_COMMIT =
  process.env.SITE_COMMIT ?? "86f96293a00aeaf57fba8cf2ea72d88bb04d8a42";
const show = Bun.spawnSync([
  "git",
  "-C",
  SITE,
  "show",
  `${SITE_COMMIT}:tools/lib/mangle-custom-properties.ts`,
]);
if (show.exitCode !== 0)
  throw new Error(
    `diff: cannot read the reference at ${SITE_COMMIT}: ${show.stderr.toString().trim()}`,
  );
const referencePath = join(
  mkdtempSync(join(tmpdir(), "shave-names-reference-")),
  "mangle-custom-properties.ts",
);
writeFileSync(referencePath, show.stdout);
const lib = await import(referencePath);
const ROOT = new URL("../..", import.meta.url).pathname;

const [dir, variantsArg = "200", seedArg = "1"] = process.argv.slice(2);
if (!dir)
  throw new Error(
    "usage: bun tasks/names/diff.ts <dump-dir> [variants] [seed]",
  );
const staged: [string, string][] = JSON.parse(
  readFileSync(join(dir, "staged.json"), "utf8"),
);
const shell: string[] = JSON.parse(
  readFileSync(join(dir, "shell.json"), "utf8"),
);

type Result =
  | {
      ok: true;
      map: [string, string][];
      dropped: string[];
      files: [string, string][];
    }
  | { ok: false; error: string };

function reference(
  files: [string, string][],
  shellSet: Set<string>,
  floor: number,
): Result {
  try {
    const staged0 = new Map(files);
    lib.assertNoDynamicPropertyNames(staged0);
    const pruned = lib.pruneUnread(staged0, (rel: string) =>
      rel.endsWith(".css"),
    );
    const before: Map<string, string> = pruned.files;
    const danglingAt = (m: Map<string, string>) =>
      [...lib.unresolved(m)].sort().join(" ");
    if (danglingAt(staged0) !== danglingAt(before))
      throw new Error("pruning changed the dangling set");
    const map: Map<string, string> = lib.planNames(before, shellSet);
    const after = new Map<string, string>();
    for (const [rel, text] of before)
      after.set(rel, lib.applyMangle(text, map));
    lib.assertIntegrity(before, after, map, floor);
    const changed = [...after].filter(
      ([rel, text]) => text !== staged0.get(rel),
    );
    return { ok: true, map: [...map], dropped: pruned.dropped, files: changed };
  } catch (error) {
    return { ok: false, error: String(error).split("\n")[0] };
  }
}

const binary = join(ROOT, "target/release/examples/custom_properties");
const scratch = mkdtempSync(join(tmpdir(), "shave-names-"));
let micros = 0;
function candidate(
  files: [string, string][],
  shellSet: Set<string>,
  floor: number,
): Result {
  writeFileSync(join(scratch, "staged.json"), JSON.stringify(files));
  writeFileSync(join(scratch, "shell.json"), JSON.stringify([...shellSet]));
  const run = Bun.spawnSync([
    binary,
    join(scratch, "staged.json"),
    join(scratch, "shell.json"),
    String(floor),
  ]);
  if (run.exitCode !== 0)
    return { ok: false, error: run.stderr.toString().split("\n")[0] };
  const out = JSON.parse(run.stdout.toString());
  micros += out.micros;
  return { ok: true, map: out.map, dropped: out.dropped, files: out.files };
}

// The first difference, or null when the two agree. Refusals agree when both refuse.
function differ(a: Result, b: Result): string | null {
  const why = (e: string) =>
    ["runtime", "pruning", "only", "dangling"].find((k) => e.includes(k)) ?? e;
  if (!a.ok && !b.ok)
    return why(a.error) === why(b.error)
      ? null
      : `both refused, for different reasons: ${a.error} vs ${b.error}`;
  if (!a.ok || !b.ok)
    return `reference ${a.ok ? "passed" : `refused (${a.error})`}, candidate ${b.ok ? "passed" : `refused (${b.error})`}`;
  if (JSON.stringify(a.map) !== JSON.stringify(b.map)) {
    const i = a.map.findIndex(
      (e, k) => JSON.stringify(e) !== JSON.stringify(b.map[k]),
    );
    return `map differs at entry ${i}: ${JSON.stringify(a.map[i])} vs ${JSON.stringify(b.map[i])} (sizes ${a.map.length}, ${b.map.length})`;
  }
  if (JSON.stringify(a.dropped) !== JSON.stringify(b.dropped))
    return `dropped differs: ${a.dropped.length} vs ${b.dropped.length}`;
  if (a.files.length !== b.files.length)
    return `changed-file count differs: ${a.files.length} vs ${b.files.length}`;
  for (let k = 0; k < a.files.length; k++) {
    const [ra, ta] = a.files[k],
      [rb, tb] = b.files[k];
    if (ra !== rb) return `changed file ${k}: ${ra} vs ${rb}`;
    if (ta !== tb) {
      let i = 0;
      while (ta[i] === tb[i]) i++;
      return `${ra} differs at char ${i}: ${JSON.stringify(ta.slice(i - 30, i + 30))} vs ${JSON.stringify(tb.slice(i - 30, i + 30))}`;
    }
  }
  return null;
}

// mulberry32: seeded, so a failing variant replays from its seed.
const rng = (seed: number) => () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};

const failures: string[] = [];
const check = (
  label: string,
  files: [string, string][],
  shellSet: Set<string>,
  floor: number,
) => {
  const a = reference(files, shellSet, floor),
    b = candidate(files, shellSet, floor);
  const d = differ(a, b);
  if (d) failures.push(`${label}: ${d}`);
  return { a, b };
};

// 1. The real tree.
const shellSet = new Set(shell);
const real = check("real tree", staged, shellSet, 80);
if (real.a.ok)
  console.log(
    `real tree: ${real.a.map.length} renamed, ${real.a.dropped.length} dropped, ${real.a.files.length} files changed`,
  );
else console.log(`real tree: reference refused: ${real.a.error}`);

// 2. Seeded variants: a random subset of files, a random shell, floor 0.
const variants = Number(variantsArg);
const seed = Number(seedArg);
let refusedBoth = 0;
for (let v = 0; v < variants; v++) {
  const r = rng(seed * 100_003 + v);
  const keep = 0.05 + r() * 0.95;
  const files = staged.filter(() => r() < keep);
  const shellPick = new Set(
    files
      .map(([rel]) => rel)
      .filter((rel) => (shellSet.has(rel) ? r() < 0.8 : r() < 0.05)),
  );
  const { a } = check(`variant seed=${seed} v=${v}`, files, shellPick, 0);
  if (!a.ok) refusedBoth++;
}
console.log(
  `${variants} variants compared, ${refusedBoth} refused by the reference`,
);

// 4. Synthetic trees from fragments aimed at the regex edges the scanners
// re-implement: style( lookbehinds with odd whitespace, BEM `--` inside a
// selector, names that prefix each other, `;}` joins, template and dynamic
// API calls, and non-ASCII text around tokens.
const FRAGMENTS = [
  "--a",
  "--ab",
  "--a-b",
  "--a-",
  "--x",
  "--tail",
  "--q",
  "--0",
  "---z",
  "--A",
  "--é",
  ":",
  " :",
  " :",
  "﻿:",
  " :",
  "\u0085:",
  ";",
  "}",
  "{",
  ";}",
  " ",
  "\n",
  "\t",
  "　",
  "var(",
  "var( ",
  "var( ",
  "style(",
  "style( ",
  "style(﻿",
  "@container style(",
  "if(style(",
  ")",
  "1px",
  "red",
  "#fff",
  ".tab--active:hover",
  "a--b:",
  "x--",
  '"',
  "'",
  "`",
  "$",
  "/* --c: 1 */",
  "é",
  "😀",
  "--blue-9",
  "--blue-95",
  "--surface-window",
  "--surface-window-2",
];
const fuzzCases = Number(process.env.FUZZ ?? 1000);
let fuzzRefused = 0;
const reasons = new Map<string, number>();
for (let c = 0; c < fuzzCases; c++) {
  const r = rng(seed * 7_919 + c + 1_000_000);
  const RARE = [
    "setProperty(",
    "setProperty( ",
    'getPropertyValue("',
    "removeProperty(`",
    "getPropertyPriority()",
    "--f-${",
  ];
  const pick = () =>
    r() < 0.01
      ? RARE[Math.floor(r() * RARE.length)]
      : FRAGMENTS[Math.floor(r() * FRAGMENTS.length)];
  const fileCount = 1 + Math.floor(r() * 4);
  const files: [string, string][] = [];
  for (let f = 0; f < fileCount; f++) {
    const ext = [".css", ".css", ".js", ".html", ".ts"][Math.floor(r() * 5)];
    let text = "";
    const n = 5 + Math.floor(r() * 60);
    for (let k = 0; k < n; k++) text += pick();
    files.push([`f${f}${ext}`, text]);
  }
  const shellPick = new Set(files.map(([rel]) => rel).filter(() => r() < 0.5));
  const before = failures.length;
  const { a } = check(`fuzz seed=${seed} c=${c}`, files, shellPick, 0);
  if (!a.ok) {
    fuzzRefused++;
    const k =
      ["runtime", "pruning", "only", "dangling"].find((w) =>
        a.error.includes(w),
      ) ?? a.error;
    reasons.set(k, (reasons.get(k) ?? 0) + 1);
  }
  if (failures.length > before)
    failures[failures.length - 1] +=
      `\n    input: ${JSON.stringify(files)} shell: ${JSON.stringify([...shellPick])}`;
}
console.log(
  `${fuzzCases} synthetic trees compared, ${fuzzRefused} refused by the reference: ${JSON.stringify([...reasons])}`,
);

// 3. Controls. Each must make `differ` report something.
const controls: [string, boolean][] = [];
if (real.b.ok && real.b.map.length > 1) {
  const swapped = structuredClone(real.b);
  [swapped.map[0][1], swapped.map[1][1]] = [
    swapped.map[1][1],
    swapped.map[0][1],
  ];
  controls.push(["swapped map entry", differ(real.a, swapped) !== null]);
  const flipped = structuredClone(real.b);
  const [rel, text] = flipped.files[0];
  flipped.files[0] = [
    rel,
    text.slice(0, 10) + (text[10] === "a" ? "b" : "a") + text.slice(11),
  ];
  controls.push(["flipped byte", differ(real.a, flipped) !== null]);
}
const planted = staged.map(([rel, text], k): [string, string] => [
  rel,
  k === 0 ? `${text}\nel.style.setProperty(name, 1);` : text,
]);
const p = {
  a: reference(planted, shellSet, 80),
  b: candidate(planted, shellSet, 80),
};
controls.push([
  "planted dynamic setProperty refused by both",
  !p.a.ok && !p.b.ok,
]);
for (const [name, caught] of controls)
  console.log(`control ${caught ? "caught" : "MISSED"}: ${name}`);

console.log(
  `candidate time: ${(micros / 1000).toFixed(1)} ms summed over every run`,
);
if (failures.length) {
  console.log(`${failures.length} DIFFERENCES`);
  for (const f of failures.slice(0, 20)) console.log(`  ${f}`);
}
process.exit(failures.length || controls.some(([, c]) => !c) ? 1 : 0);
