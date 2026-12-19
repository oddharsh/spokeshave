// path-fuzz.ts: does shave's path rewriting keep every shape? Writes seeded
// random <path d> data as SVG files, runs the real driver over them, and
// checks each output with the SVG oracle's path comparison, which shares no
// code with shave_xml_minifier.
//
//   bun tasks/path-fuzz.ts [paths=3000] [seed=1]
//
// Coordinates come from a small pool, so equal x or y (H and V), reflected
// control points (S and T) and zero-length segments come up often. Some
// segments come as smooth pairs, absolute C then C (or Q then Q) whose first
// control mirrors the last one, which shave can only write shorter as S or T.
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import oracle from "./oracle/xml.ts";

const ROOT = join(import.meta.dir, "..");
const count = Number(process.argv[2] ?? 3000);
let seed = Number(process.argv[3] ?? 1);
const random = () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = <T>(items: readonly T[]): T =>
  items[Math.floor(random() * items.length)]!;

const NUMBERS = [
  "0",
  "1",
  "2",
  "-1",
  "-2",
  "3",
  "10",
  "-10",
  ".5",
  "-.5",
  "1.5",
  "0.25",
  "-0.125",
  "2.50",
  "+3",
  "100",
  "0.1",
  "0.2",
  "-0.3",
];
const LETTERS = [
  "M",
  "m",
  "L",
  "l",
  "H",
  "h",
  "V",
  "v",
  "C",
  "c",
  "S",
  "s",
  "Q",
  "q",
  "T",
  "t",
  "A",
  "a",
  "Z",
  "z",
];
const ARITY: Record<string, number> = {
  m: 2,
  l: 2,
  h: 1,
  v: 1,
  c: 6,
  s: 4,
  q: 4,
  t: 2,
  a: 7,
  z: 0,
};

function path(): string {
  const parts = [pick(["M", "m"]), pick(NUMBERS), pick(NUMBERS)];
  const segments = 1 + Math.floor(random() * 8);
  for (let s = 0; s < segments; s++) {
    if (random() < 0.15) {
      const n = () => Math.floor(random() * 21) - 10;
      const [cx, cy, x, y] = [n(), n(), n(), n()];
      const mirrored = `${2 * x - cx} ${2 * y - cy}`;
      parts.push(
        ...(random() < 0.5
          ? `C ${n()} ${n()} ${cx} ${cy} ${x} ${y} C ${mirrored} ${n()} ${n()} ${n()} ${n()}`
          : `Q ${cx} ${cy} ${x} ${y} Q ${mirrored} ${n()} ${n()}`
        ).split(" "),
      );
      continue;
    }
    const letter = pick(LETTERS);
    // Leave the letter out a third of the time, so the previous one repeats.
    const repeat = s > 0 && random() < 0.33 && !/z/i.test(parts.at(-1)!);
    const command = repeat ? "" : letter;
    const arity = ARITY[(repeat ? "l" : letter).toLowerCase()]!;
    if (repeat) {
      // A bare pair continues as L after M, and as the last command otherwise;
      // a pair always fits those.
      const last = [...parts].reverse().find((p) => /^[A-Za-z]$/.test(p))!;
      const lower = last.toLowerCase();
      const n = lower === "m" ? 2 : ARITY[lower]!;
      for (let k = 0; k < n; k++)
        parts.push(
          lower === "a" && (k === 3 || k === 4)
            ? pick(["0", "1"])
            : pick(NUMBERS),
        );
      continue;
    }
    parts.push(command);
    for (let k = 0; k < arity; k++)
      parts.push(
        /a/i.test(letter) && (k === 3 || k === 4)
          ? pick(["0", "1"])
          : pick(NUMBERS),
      );
  }
  return parts.join(" ").replace(/ ([A-Za-z]) /g, "$1");
}

const dir = mkdtempSync(join(tmpdir(), "path-fuzz-"));
const entries = Array.from({ length: count }, (_, k) => {
  const rel = `p${k}.svg`;
  const source = `<svg xmlns="http://www.w3.org/2000/svg"><path d="${path()}"/></svg>`;
  writeFileSync(join(dir, rel), source);
  return { rel, kind: "svg", source: join(dir, rel) };
});
writeFileSync(join(dir, "manifest.json"), JSON.stringify(entries));
const out = join(dir, "out");
const run = Bun.spawnSync(
  [join(ROOT, "target/release/examples/site"), join(dir, "manifest.json"), out],
  { stderr: "pipe" },
);
if (run.exitCode !== 0 && !run.stderr.toString().includes("failed"))
  throw new Error(`driver: ${run.stderr.toString().slice(-2000)}`);

let differ = 0;
let refused = 0;
let saved = 0;
for (const entry of entries) {
  const source = readFileSync(entry.source, "utf8");
  let output: string;
  try {
    output = readFileSync(join(out, entry.rel), "utf8");
  } catch {
    refused++;
    continue;
  }
  saved += source.length - output.length;
  const verdict = await oracle.check(source, output);
  if (!verdict.ok) {
    differ++;
    if (differ <= 5)
      console.log(`DIFFER ${source}\n    -> ${output}\n    ${verdict.reason}`);
  }
}
console.log(
  `${count} paths, seed ${process.argv[3] ?? 1}: ${differ} differ, ${refused} refused, ${saved} B saved`,
);
if (differ) process.exit(1);
