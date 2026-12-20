// Offline order training. The reference is only a comparison target. Persist
// declaration positions, never CSS. Rust validates each crossing on replay.
import { join } from "node:path";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import css from "./oracle/css.ts";
import type { Entry } from "./oracle/types.ts";

const [manifest, destination] = process.argv.slice(2);
if (!manifest || !destination)
  throw Error(
    "usage: SITE=... bun tasks/pick-styles.ts inputs.json output.json",
  );
type Move = [number, number, number];
const rows: (Entry & { pick?: object })[] = JSON.parse(
  readFileSync(manifest, "utf8"),
);
const sheets = rows.filter((e) => e.kind === "css");
if (!sheets.length) throw Error("no sheets");
const temp = mkdtempSync(join(tmpdir(), "shave-styles-"));
const plans = new Map<string, { css_dictionary: number; css_moves: Move[] }>();
const targets = new Map<string, string>();
function print() {
  const file = join(temp, "inputs.json");
  writeFileSync(file, JSON.stringify(sheets));
  const result = Bun.spawnSync([
    join(import.meta.dir, "../target/release/examples/site"),
    file,
    temp,
  ]);
  if (!result.success)
    throw Error(result.stderr.toString() + result.stdout.toString());
}
// This proposes moves for flat declaration lists. The second native print
// must match exactly, including strings, URLs, nested rules and fallbacks.
const blocks = (text: string) =>
  Array.from(text.matchAll(/\{([^{}]+)\}/g), (m) =>
    m[1]!.split(/;(?![^()]*\))/).map((v) => v.split(":", 1)[0]!),
  );
try {
  for (const entry of sheets) {
    const source = readFileSync(entry.source, "utf8");
    let hash = 0x811c9dc5;
    for (let i = 0; i < source.length; i++)
      hash = Math.imul(hash ^ source.charCodeAt(i), 0x01000193);
    const plan = { css_dictionary: hash >>> 0, css_moves: [] as Move[] };
    plans.set(entry.rel, plan);
    entry.pick = plan;
    targets.set(entry.rel, await css.reference(source, entry));
  }
  print();
  for (const { rel } of sheets) {
    const actual = blocks(readFileSync(join(temp, rel), "utf8"));
    const moves = plans.get(rel)!.css_moves;
    for (const [index, want] of blocks(targets.get(rel)!).entries()) {
      const have = actual[index];
      if (!have || have.length !== want.length)
        throw Error("different block " + rel);
      for (let i = want.length - 1; i >= 0; i--) {
        const j = have.lastIndexOf(want[i]!, i);
        if (j < 0) throw Error("different declarations " + rel);
        if (i !== j) {
          have.splice(i, 0, ...have.splice(j, 1));
          moves.push([index, j, i]);
        }
      }
    }
  }
  print();
  for (const { rel } of sheets)
    if (readFileSync(join(temp, rel), "utf8") !== targets.get(rel))
      throw Error("dictionary mismatch " + rel);
  writeFileSync(destination, JSON.stringify(rows));
} finally {
  rmSync(temp, { recursive: true, force: true });
}
