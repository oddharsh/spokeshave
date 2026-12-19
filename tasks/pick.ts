// Offline search. Replay the resulting manifest with the same release driver.
// Run tasks/oracle.ts with HTML_ORACLE=dom on the replay before using any picks.
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { alphaEquivalent } from "../src/rename.ts";
import { brotli, STARTS } from "./js/permute.ts";
import type { Entry } from "./oracle/types.ts";

const [manifest, destination] = process.argv.slice(2);
if (!manifest || !destination)
  throw new Error("usage: bun tasks/pick.ts corpus.json picks.json");
type Pick =
  | { seed: number }
  | { sort_by_name: boolean; omit_head_body_start_tags: boolean };
const entries: (Entry & { pick?: Pick })[] = JSON.parse(
  readFileSync(manifest, "utf8"),
);
const paths = new Set<string>();
for (const entry of entries) {
  if (
    !entry.rel ||
    entry.rel.startsWith("/") ||
    entry.rel.split("/").some((x) => !x || x === "." || x === "..") ||
    paths.has(entry.rel) ||
    entry.rel === "report.json"
  )
    throw new Error(`invalid or duplicate path: ${entry.rel}`);
  paths.add(entry.rel);
  delete entry.pick;
}
// An older executable silently ignores the new manifest fields.
const build = Bun.spawnSync(
  ["cargo", "build", "--release", "-p", "shave", "--example", "site"],
  { cwd: join(import.meta.dir, "..") },
);
if (!build.success) throw new Error(build.stderr.toString() || "build failed");
const expected = new Map<string, string>();
const dir = mkdtempSync(join(tmpdir(), "shave-"));
const input = join(dir, "input.json");
const out = join(dir, "out");
const driver = join(import.meta.dir, "../target/release/examples/site");
function run(rows: Entry[]) {
  writeFileSync(input, JSON.stringify(rows));
  const result = Bun.spawnSync([driver, input, out]);
  if (!result.success)
    throw new Error(result.stderr.toString() || "driver failed");
}
const read = (e: Entry) => readFileSync(join(out, e.rel), "utf8");
try {
  run(entries);
  for (const kind of ["js", "html"]) {
    const files = entries.filter((e) => e.kind === kind);
    if (!files.length) continue;
    const base = files.map(read);
    const sizes = base.map(brotli);
    const total = () => sizes.reduce((a, b) => a + b, 0);
    const before = total();
    for (let i = 1; i < (kind === "js" ? STARTS : 4); i++) {
      const pick =
        kind === "js"
          ? { seed: i }
          : { sort_by_name: !!(i & 1), omit_head_body_start_tags: !!(i & 2) };
      run(files.map((e) => ({ ...e, pick })));
      files.forEach((e, k) => {
        const code = read(e);
        if (code === base[k]) return;
        const size = brotli(code);
        if (size >= sizes[k]) return;
        if (
          kind === "js" &&
          !alphaEquivalent(base[k], code, {
            module: !!e.module,
            toplevel: !!e.module,
          })
        )
          throw new Error(`${e.rel}: seed ${i} changed bindings`);
        sizes[k] = size;
        e.pick = pick;
        expected.set(e.rel, code);
      });
    }
    console.log(
      `${kind}: ${before} -> ${total()} B q11, ${files.filter((e) => e.pick).length}/${files.length} changed`,
    );
  }
  // Verify picks together, with the complete set of cross-file facts.
  run(entries);
  for (const entry of entries) {
    if (entry.pick && read(entry) !== expected.get(entry.rel))
      throw new Error(`${entry.rel}: replay differs from the scored output`);
  }
  writeFileSync(destination, JSON.stringify(entries, null, 1) + "\n", {
    flag: "wx",
  });
} finally {
  rmSync(dir, { recursive: true, force: true });
}
