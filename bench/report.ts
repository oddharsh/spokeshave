// results.jsonl -> report.md: per corpus, each cell's best median of the two
// repetitions in ms, its ratio to terser, and "±" when the reps differ by over 15%.
import { readFileSync, writeFileSync } from "node:fs";

type Row = {
  rt: string;
  corpus: string;
  mode: string;
  parser: string;
  median_ms?: number;
  failed: number;
};
const rows = (
  readFileSync(`${import.meta.dir}/results.jsonl`, "utf8")
    .trim()
    .split("\n")
    .map((l) => JSON.parse(l)) as Row[]
).filter((r) => r.median_ms != null);
const PARSERS = [
  "terser",
  "acorn",
  "meriyah",
  "babel",
  "swc-core",
  "swc-wasm",
  "oxc",
  "oxc-raw",
  "swc-next",
  "yuku",
];
const RUNTIMES = ["bun", "node"].filter((rt) => rows.some((r) => r.rt === rt));
const MODES = ["parse", "walk", "scope"].filter((m) =>
  rows.some((r) => r.mode === m),
);
const columns = RUNTIMES.flatMap((rt) => MODES.map((mode) => ({ rt, mode })));

const cell = (rt: string, corpus: string, mode: string, parser: string) => {
  const hits = rows.filter(
    (r) =>
      r.rt === rt &&
      r.corpus === corpus &&
      r.mode === mode &&
      r.parser === parser,
  );
  if (!hits.length) return null;
  const meds = hits.map((r) => r.median_ms!).sort((a, b) => a - b);
  return {
    best: meds[0]!,
    spread: (100 * (meds.at(-1)! - meds[0]!)) / meds[0]!,
    failed: hits[0]!.failed,
  };
};

let md = "";
for (const corpus of ["minified", "twins", "census"]) {
  if (!rows.some((r) => r.corpus === corpus)) continue;
  md += `\n### ${corpus}\n\n| parser | ${columns.map((c) => `${c.rt} ${c.mode}`).join(" | ")} |\n|---|${"---|".repeat(columns.length)}\n`;
  for (const p of PARSERS) {
    const cols = columns.map(({ rt, mode }) => {
      const c = cell(rt, corpus, mode, p),
        base = cell(rt, corpus, mode, "terser");
      if (!c) return "";
      const ratio = base ? ` (${(base.best / c.best).toFixed(1)}x)` : "";
      return `${c.best.toFixed(1)}${ratio}${c.failed ? ` ${c.failed} fail` : ""}${c.spread > 15 ? " ±" : ""}`;
    });
    if (cols.some(Boolean)) md += `| ${p} | ${cols.join(" | ")} |\n`;
  }
}
writeFileSync(`${import.meta.dir}/report.md`, md);
console.log(md);
