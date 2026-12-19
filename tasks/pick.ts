// Offline search. Replay the resulting manifest with the same release driver.
// Run tasks/oracle.ts with HTML_ORACLE=dom on the replay before using any picks.
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { alphaEquivalent } from "../src/rename.ts";
import { brotli, STARTS } from "./js/permute.ts";
import type { Entry } from "./oracle/types.ts";

const [manifest, destination, search, publicDir] = process.argv.slice(2);
const wire = search === "--wire-js";
const deep = wire || search === "--deep-js";
if (
  !manifest ||
  !destination ||
  (search && !deep) ||
  process.argv.length > 6 ||
  (wire && (!publicDir || !process.env.SITE))
)
  throw new Error(
    "usage: bun tasks/pick.ts corpus.json picks.json [--deep-js [prior-shave-public-dir] | --wire-js public-dir]",
  );
type Pick =
  | { seed: number }
  | { variant: number; allocation: { source_hash: number; names: string[] } }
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
  if (!wire) delete entry.pick;
}
// An older executable silently ignores the new manifest fields.
const build = Bun.spawnSync(
  [
    "cargo",
    "build",
    "--release",
    "-p",
    "shave",
    "--example",
    "site",
    ...(deep ? ["--example", "train_js"] : []),
  ],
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
  if (wire) for (const entry of entries) expected.set(entry.rel, read(entry));
  for (const kind of ["js", "html"]) {
    const files = entries.filter((e) => e.kind === kind);
    if (!files.length) continue;
    const base = files.map(read);
    const sizes = base.map(brotli);
    const total = () => sizes.reduce((a, b) => a + b, 0);
    const before = total();
    for (let i = 1; !wire && i < (kind === "js" ? STARTS : 4); i++) {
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
    if (deep && kind === "js") {
      // Each search is CPU-bound. Start the largest scripts first.
      const work = files
        .map((file, i) => ({ file, i }))
        .sort((a, b) => base[b.i]!.length - base[a.i]!.length)
        .values();
      const worker = async () => {
        for (const { file, i } of work) {
          const job = Bun.spawn(
            [process.execPath, join(import.meta.dir, "js/train.ts")],
            {
              stdin: Buffer.from(
                JSON.stringify({
                  file,
                  publicDir,
                  wire,
                }),
              ),
              stdout: "pipe",
              stderr: "pipe",
            },
          );
          const [status, stdout, stderr] = await Promise.all([
            job.exited,
            new Response(job.stdout).text(),
            new Response(job.stderr).text(),
          ]);
          if (status !== 0) throw new Error(`${file.rel}: ${stderr}`);
          if (stderr) console.error(stderr.trim());
          const { pick, code, replacesInvalidSeed } = JSON.parse(stdout);
          const size = brotli(code);
          if (
            wire ? code === base[i] : size >= sizes[i]! && !replacesInvalidSeed
          )
            continue;
          const { compare } = await import("../src/oracle.ts");
          const source = readFileSync(file.source, "utf8");
          const mode = file.module ? "module" : "script";
          const verdict = await compare(
            { code: source, kind: mode },
            { code, kind: mode },
          );
          if (verdict.kind !== "same")
            throw new Error(`${file.rel}: VM oracle ${verdict.kind}`);
          sizes[i] = size;
          file.pick = pick;
          expected.set(file.rel, code);
        }
      };
      await Promise.all(
        Array.from({ length: Math.min(files.length, 8) }, worker),
      );
    }
    console.log(
      `${kind}: ${before} -> ${total()} B q11, ${files.filter((e) => e.pick).length}/${files.length} changed`,
    );
  }
  // Verify picks together, with the complete set of cross-file facts.
  run(entries);
  for (const entry of entries) {
    if (
      (entry.pick || expected.has(entry.rel)) &&
      read(entry) !== expected.get(entry.rel)
    )
      throw new Error(`${entry.rel}: replay differs from the scored output`);
  }
  writeFileSync(destination, JSON.stringify(entries, null, 1) + "\n", {
    flag: "wx",
  });
} finally {
  rmSync(dir, { recursive: true, force: true });
}
