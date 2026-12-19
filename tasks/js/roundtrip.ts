// Hold shave's parser and printer to acorn: for every corpus script, acorn's
// tree of print(parse(source)) must equal acorn's tree of the source, with
// positions and raw literal text stripped. Printing twice must give the same
// text. A planted `===` to `!==` swap must be caught, or the comparison is
// blind.
//
//   cargo build --release -p shave_ecma_codegen --example roundtrip
//   bun tasks/js/roundtrip.ts ~/noodling/shave-corpus/corpus.json

import { createRequire } from "node:module";
import { readFileSync, writeFileSync, mkdtempSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";

// acorn comes from terser's own tree, so the check parses with the acorn
// terser uses; that copy ships no types this project can see.
type Acorn = {
  parse(
    text: string,
    options: { ecmaVersion: "latest"; sourceType: "module" | "script" },
  ): unknown;
};
const require = createRequire(import.meta.url);
const acorn = require(
  require.resolve("acorn", { paths: [require.resolve("terser")] }),
) as Acorn;
const binary = join(import.meta.dir, "../../target/release/examples/roundtrip");

type Entry = { rel: string; kind: string; module: boolean; source: string };

function parse(text: string): { tree: unknown; module: boolean } {
  try {
    return {
      tree: acorn.parse(text, { ecmaVersion: "latest", sourceType: "script" }),
      module: false,
    };
  } catch {
    return {
      tree: acorn.parse(text, { ecmaVersion: "latest", sourceType: "module" }),
      module: true,
    };
  }
}

const DROP = new Set(["start", "end", "loc", "range", "raw"]);
function normalize(node: unknown): unknown {
  if (typeof node === "bigint") return `${node}n`;
  if (node instanceof RegExp) return String(node);
  if (Array.isArray(node)) return node.map(normalize);
  if (node === null || typeof node !== "object") return node;
  const out: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(node))
    if (!DROP.has(key)) out[key] = normalize(value);
  return out;
}
const shape = (text: string) => JSON.stringify(normalize(parse(text).tree));

/** The first path where two normalized trees differ, for the failure message. */
function firstDiff(a: unknown, b: unknown, path = "$"): string | null {
  if (JSON.stringify(a) === JSON.stringify(b)) return null;
  if (a && b && typeof a === "object" && typeof b === "object") {
    for (const key of new Set([...Object.keys(a), ...Object.keys(b)])) {
      const found = firstDiff(
        (a as any)[key],
        (b as any)[key],
        `${path}.${key}`,
      );
      if (found) return found;
    }
  }
  return `${path}: ${JSON.stringify(a)?.slice(0, 120)} vs ${JSON.stringify(b)?.slice(0, 120)}`;
}

const dir = mkdtempSync(join(tmpdir(), "shave-roundtrip-"));
function shave(text: string, module: boolean): string {
  const path = join(dir, "in.js");
  writeFileSync(path, text);
  const run = Bun.spawnSync([binary, path, module ? "module" : "script"]);
  if (run.exitCode !== 0) throw new Error(run.stderr.toString().trim());
  return run.stdout.toString();
}

const manifest: Entry[] = JSON.parse(readFileSync(process.argv[2]!, "utf8"));
let failed = 0;
let bytesIn = 0;
let bytesOut = 0;
let controlCaught = 0;
let controlTried = 0;
for (const entry of manifest.filter((e) => e.kind === "js")) {
  const source = readFileSync(entry.source, "utf8");
  const { module } = parse(source);
  let printed: string;
  try {
    printed = shave(source, module);
  } catch (error) {
    failed++;
    console.log(
      `FAIL ${entry.rel}: shave refused: ${(error as Error).message}`,
    );
    continue;
  }
  bytesIn += source.length;
  bytesOut += printed.length;
  let problem: string | null = null;
  try {
    const want = normalize(parse(source).tree);
    const got = normalize(parse(printed).tree);
    problem = firstDiff(want, got);
    if (!problem && shave(printed, module) !== printed)
      problem = "printing twice changed the text";
  } catch (error) {
    problem = `acorn rejects the output: ${(error as Error).message}`;
  }
  if (problem) {
    failed++;
    console.log(`FAIL ${entry.rel}: ${problem}`);
  } else {
    console.log(`ok   ${entry.rel} (${source.length} -> ${printed.length} B)`);
  }
  // Control: a one-operator change must change the tree.
  const planted = printed.replace("===", "!==");
  if (planted !== printed) {
    controlTried++;
    if (shape(planted) !== shape(source)) controlCaught++;
  }
}
console.log(
  `\n${failed} failed; ${bytesIn} -> ${bytesOut} B (whitespace and comments only); control caught ${controlCaught}/${controlTried}`,
);
process.exit(
  failed === 0 && controlCaught === controlTried && controlTried > 0 ? 0 : 1,
);
