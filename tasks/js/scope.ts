// Hold shave_ecma_scope to terser's figure_out_scope. Both must put every
// identifier occurrence in the same symbol, or both call it global. Symbols
// are compared as a partition of occurrence offsets, so the two tools may
// number them and pick "the" declaration differently. A control merges two of
// shave's symbols and must be caught.
//
//   cargo build --release -p shave_ecma_scope --example scope
//   bun tasks/js/scope.ts ~/noodling/shave-corpus/corpus.json [extra.js...]

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { isModule, isScopeSymbol, terser } from "./terser-internals.ts";

const binary = join(import.meta.dir, "../../target/release/examples/scope");

type Entry = { rel: string; kind: string; source: string; module: boolean };

function terserOccurrences(
  text: string,
  module: boolean,
): Map<number, unknown> {
  // terser counts UTF-16 units; shave counts bytes.
  const byteAt = new Uint32Array(text.length + 1);
  for (let i = 0, bytes = 0; i <= text.length; i++) {
    byteAt[i] = bytes;
    const code = text.charCodeAt(i);
    bytes +=
      code < 0x80
        ? 1
        : code < 0x800
          ? 2
          : code >= 0xd800 && code < 0xdc00
            ? 4
            : code >= 0xdc00 && code < 0xe000
              ? 0
              : 3;
  }
  const ast = terser.parse(text, { module });
  ast.figure_out_scope({ module });
  const out = new Map<number, unknown>();
  ast.walk(
    new terser.TreeWalker((node: any) => {
      if (!isScopeSymbol(node)) return;
      const def = node.thedef ?? node.definition?.();
      // terser starts a symbol at a wrapping token in `(a)` and `async (a) =>`,
      // so step forward to the name itself.
      const word = new RegExp(
        `(?<![\\w$])${node.name.replaceAll("$", "\\$")}(?![\\w$])`,
        "g",
      );
      word.lastIndex = node.start.pos;
      const at = word.exec(text)!.index;
      out.set(byteAt[at]!, !def || def.undeclared ? "global" : def);
    }),
  );
  return out;
}

function shaveOccurrences(path: string, module: boolean): Map<number, string> {
  const run = Bun.spawnSync([binary, path, module ? "module" : "script"]);
  if (run.exitCode !== 0) throw new Error(run.stderr.toString().trim());
  const out = new Map<number, string>();
  for (const line of run.stdout.toString().trim().split("\n")) {
    const [start, what] = line.split(" ");
    out.set(Number(start), what!);
  }
  return out;
}

/** Problems, comparing the partitions; `merge` plants the control. */
function compare(
  ours: Map<number, string>,
  theirs: Map<number, unknown>,
): string[] {
  const problems: string[] = [];
  for (const at of ours.keys())
    if (!theirs.has(at)) problems.push(`@${at}: only shave sees an identifier`);
  for (const at of theirs.keys())
    if (!ours.has(at)) problems.push(`@${at}: only terser sees an identifier`);
  const toTheirs = new Map<string, unknown>();
  const toOurs = new Map<unknown, string>();
  for (const [at, symbol] of ours) {
    const def = theirs.get(at);
    if (def === undefined) continue;
    if ((symbol === "global") !== (def === "global")) {
      problems.push(
        `@${at}: shave says ${symbol}, terser says ${def === "global" ? "global" : "bound"}`,
      );
      continue;
    }
    if (symbol === "global") continue;
    if (toTheirs.has(symbol) && toTheirs.get(symbol) !== def)
      problems.push(`@${at}: shave symbol ${symbol} is 2 terser symbols`);
    if (toOurs.has(def) && toOurs.get(def) !== symbol)
      problems.push(
        `@${at}: terser symbol is shave symbols ${toOurs.get(def)} and ${symbol}`,
      );
    toTheirs.set(symbol, def);
    toOurs.set(def, symbol);
  }
  return problems;
}

const manifest: Entry[] = JSON.parse(readFileSync(process.argv[2]!, "utf8"));
const files = manifest
  .filter((e) => e.kind === "js")
  .map((e) => ({ rel: e.rel, path: e.source, module: e.module }));
// An extra file has no declared kind, so its text decides.
for (const extra of process.argv.slice(3))
  files.push({
    rel: extra,
    path: extra,
    module: isModule(readFileSync(extra, "utf8")),
  });

let failed = 0;
let caught = 0;
let tried = 0;
for (const { rel, path, module } of files) {
  const text = readFileSync(path, "utf8");
  let ours: Map<number, string>;
  try {
    ours = shaveOccurrences(path, module);
  } catch (error) {
    failed++;
    console.log(`FAIL ${rel}: ${(error as Error).message}`);
    continue;
  }
  const theirs = terserOccurrences(text, module);
  const problems = compare(ours, theirs);
  const symbols = new Set([...ours.values()].filter((s) => s !== "global"));
  if (problems.length) {
    failed++;
    console.log(
      `FAIL ${rel}: ${problems.length} problems\n  ${problems.slice(0, 8).join("\n  ")}`,
    );
  } else {
    console.log(
      `ok   ${rel} (${ours.size} occurrences, ${symbols.size} symbols)`,
    );
  }
  // Control: fold the second symbol into the first.
  const [first, second] = [...symbols];
  if (first && second) {
    tried++;
    const merged = new Map(
      [...ours].map(([at, s]) => [at, s === second ? first : s]),
    );
    if (compare(merged, theirs).length) caught++;
  }
}
console.log(`\n${failed} failed; control caught ${caught}/${tried}`);
process.exit(failed === 0 && caught === tried ? 0 : 1);
