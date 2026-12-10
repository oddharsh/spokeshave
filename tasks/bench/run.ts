// run.ts: the per-layer JS benchmark, end to end, in one command.
//
//   bun tasks/bench/run.ts ~/noodling/shave-corpus/corpus.json <out-dir>
//
// Builds tasks/bench (its own cargo workspace and target dir), times oxc and
// swc-next layer by layer in Rust and terser layer by layer in Bun, times
// five whole pipelines for reference, then prints the tables in
// docs/architecture/js-bench.md with the controls. Writes everything under
// <out-dir>. Set BENCH_ITERS to change the 25 measured iterations.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { brotliCompressSync, constants as zlib } from "node:zlib";
import { compare, parsesAsScript } from "../../src/oracle.ts";

const [corpusPath, outDir] = process.argv.slice(2);
if (!corpusPath || !outDir)
  throw new Error("usage: run.ts <corpus.json> <out-dir>");
const BENCH = new URL(".", import.meta.url).pathname;
const sh = (cmd: string[], env: Record<string, string> = {}) => {
  const r = Bun.spawnSync(cmd, {
    env: { ...process.env, ...env },
    stdout: "inherit",
    stderr: "pipe",
  });
  if (r.exitCode !== 0)
    throw new Error(`${cmd.join(" ")}: ${r.stderr.toString().slice(-2000)}`);
};

type Entry = { rel: string; kind: string; module?: boolean; source: string };
const entries = (JSON.parse(readFileSync(corpusPath, "utf8")) as Entry[])
  .filter((e) => e.kind === "js")
  .map((e) => ({
    ...e,
    module: !!e.module,
    parse_module: !!e.module || !parsesAsScript(readFileSync(e.source, "utf8")),
  }));
mkdirSync(outDir, { recursive: true });
const corpus = `${outDir}/bench-corpus.json`;
writeFileSync(corpus, JSON.stringify(entries));

const target = `${BENCH}target`;
if (!process.env.BENCH_SKIP_RUN) {
  sh(["cargo", "build", "--release", "--manifest-path", `${BENCH}Cargo.toml`], {
    CARGO_TARGET_DIR: target,
  });
  sh([`${target}/release/js-bench`, corpus, outDir]);
  sh(["bun", `${BENCH}js.ts`, corpus, outDir]);
  // Controls: the same harness with one layer made 2x slower.
  for (const dir of ["plant-rust", "plant-js"])
    mkdirSync(`${outDir}/${dir}`, { recursive: true });
  sh([`${target}/release/js-bench`, corpus, `${outDir}/plant-rust`], {
    BENCH_PLANT: "oxc/compress",
  });
  sh(["bun", `${BENCH}js.ts`, corpus, `${outDir}/plant-js`], {
    BENCH_PLANT: "terser/compress",
  });
}

type Report = {
  iterations: number;
  files: { rel: string; bytes: number; layers: Record<string, number[]> }[];
};
const load = (path: string): Report => JSON.parse(readFileSync(path, "utf8"));
const median = (xs: number[]) => {
  const s = [...xs].sort((a, b) => a - b);
  return s.length % 2
    ? s[(s.length - 1) / 2]!
    : (s[s.length / 2 - 1]! + s[s.length / 2]!) / 2;
};
const pct = (xs: number[], p: number) =>
  [...xs].sort((a, b) => a - b)[
    Math.min(xs.length - 1, Math.floor(p * xs.length))
  ]!;

// Per layer: iteration i summed over every file gives one total per iteration;
// report the median and p10..p90 of those totals.
const summarize = (report: Report) => {
  const keys = [...new Set(report.files.flatMap((f) => Object.keys(f.layers)))];
  const out = new Map<
    string,
    { median_ms: number; p10_ms: number; p90_ms: number }
  >();
  for (const key of keys) {
    const n = report.files[0]!.layers[key]!.length;
    const totals = Array.from({ length: n }, (_, i) =>
      report.files.reduce((s, f) => s + f.layers[key]![i]!, 0),
    );
    out.set(key, {
      median_ms: median(totals) / 1e6,
      p10_ms: pct(totals, 0.1) / 1e6,
      p90_ms: pct(totals, 0.9) / 1e6,
    });
  }
  return out;
};

const rust = load(`${outDir}/rust.json`);
const js = load(`${outDir}/js.json`);
const bytesIn = rust.files.reduce((s, f) => s + f.bytes, 0);
const layers = new Map([...summarize(rust), ...summarize(js)]);
const ms = (x: number) => x.toFixed(2);
const mbs = (t: number) => (bytesIn / 1e6 / (t / 1e3)).toFixed(1);

const lines: string[] = [];
const say = (s = "") => lines.push(s);
say(
  `${entries.length} files, ${bytesIn} B in; ${rust.iterations} measured iterations after 5 warm-up runs.`,
);
say();
say("| Engine | Layer | Median ms (27 files) | p10..p90 ms | MB/s |");
say("| --- | --- | ---: | ---: | ---: |");
const order = [
  "oxc/parse",
  "oxc/semantic",
  "oxc/compress",
  "oxc/mangle-semantic",
  "oxc/mangle",
  "oxc/codegen",
  "swc-next/parse",
  "swc-next/semantic",
  "swc-next/minify",
  "swc-next/compress-only",
  "swc-next/mangle-only",
  "swc-next/codegen",
  "terser/parse",
  "terser/compress",
  "terser/scope",
  "terser/mangle",
  "terser/output",
];
for (const key of order) {
  const l = layers.get(key)!;
  const [engine, layer] = key.split("/");
  say(
    `| ${engine} | ${layer} | ${ms(l.median_ms)} | ${ms(l.p10_ms)}..${ms(l.p90_ms)} | ${mbs(l.median_ms)} |`,
  );
}
const sum = (keys: string[]) =>
  keys.reduce((s, k) => s + layers.get(k)!.median_ms, 0);
const pipelines: [string, number][] = [
  ["oxc (sum of 6 layers)", sum(order.slice(0, 6))],
  [
    "swc-next (parse + minify + codegen)",
    sum(["swc-next/parse", "swc-next/minify", "swc-next/codegen"]),
  ],
  ["terser (sum of 5 layers)", sum(order.slice(12))],
  ...[
    "oxc-npm",
    "esbuild",
    "bun-transpiler",
    "bun-build",
    "swc-wasm",
    "terser-minify",
  ].map(
    (n) =>
      [`${n} (whole call)`, layers.get(`${n}/total`)!.median_ms] as [
        string,
        number,
      ],
  ),
];
say();
say("| Pipeline | Median ms | MB/s |");
say("| --- | ---: | ---: |");
for (const [name, t] of pipelines) say(`| ${name} | ${ms(t)} | ${mbs(t)} |`);

const brotli = (text: string) =>
  brotliCompressSync(Buffer.from(text), {
    params: {
      [zlib.BROTLI_PARAM_QUALITY]: 11,
      [zlib.BROTLI_PARAM_SIZE_HINT]: Buffer.byteLength(text),
    },
  }).length;
const read = (engine: string, variant: string, rel: string) =>
  readFileSync(`${outDir}/${engine}/${variant}/${rel}`, "utf8");
const total = (engine: string, variant: string) =>
  entries.reduce((s, e) => s + brotli(read(engine, variant, e.rel)), 0);
const sourceBrotli = entries.reduce(
  (s, e) => s + brotli(readFileSync(e.source, "utf8")),
  0,
);
say();
say(`Bytes, brotli q11 summed over 27 files (source: ${sourceBrotli} B).`);
say();
say("| Engine | Parse + print | + compress | + compress + mangle |");
say("| --- | ---: | ---: | ---: |");
for (const engine of ["oxc", "swc-next", "terser"])
  say(
    `| ${engine} | ${total(engine, "print")} | ${total(engine, "compress")} | ${total(engine, "full")} |`,
  );
for (const engine of [
  "oxc-npm",
  "esbuild",
  "bun-transpiler",
  "bun-build",
  "swc-wasm",
  "terser-minify",
])
  say(`| ${engine} | | | ${total(engine, "full")} |`);

// Oracle: each engine's full output against its source, in this repo's vm oracle.
say();
say("| Engine | vm oracle: same / 27 | Failures |");
say("| --- | ---: | --- |");
const kindOf = (e: (typeof entries)[number]) =>
  (e.parse_module ? "module" : "script") as "module" | "script";
for (const engine of [
  "oxc",
  "swc-next",
  "terser",
  "oxc-npm",
  "esbuild",
  "bun-transpiler",
  "bun-build",
  "swc-wasm",
  "terser-minify",
]) {
  const failed: string[] = [];
  for (const e of entries) {
    const v = await compare(
      { code: readFileSync(e.source, "utf8"), kind: kindOf(e) },
      { code: read(engine, "full", e.rel), kind: kindOf(e) },
    );
    if (v.kind !== "same") failed.push(`${e.rel} (${v.kind})`);
  }
  say(
    `| ${engine} | ${entries.length - failed.length} | ${failed.join(", ")} |`,
  );
}

// Controls.
say();
const identical = (a: string, b: string) =>
  entries.filter((e) => read(a, "full", e.rel) === read(b, "full", e.rel))
    .length;
say(
  `- oxc layered in Rust vs npm oxc-minify 0.161.0, same options: ${identical("oxc", "oxc-npm")}/27 byte-identical.`,
);
say(
  `- terser layered through its AST API vs terser.minify_sync: ${identical("terser", "terser-minify")}/27 byte-identical.`,
);
const mutated = entries.find((e) => e.rel === "lens-boot.js")!;
const good = read("oxc", "full", mutated.rel);
const bad = good.replace("`url`", "`urk`");
const verdict = await compare(
  { code: readFileSync(mutated.source, "utf8"), kind: kindOf(mutated) },
  { code: bad, kind: kindOf(mutated) },
);
say(
  `- Planted mutation (\`url\` to \`urk\` in oxc's lens-boot.js, ${good === bad ? "NOT APPLIED" : "applied"}): oracle says ${verdict.kind}.`,
);
for (const [dir, file, key] of [
  ["plant-rust", "rust.json", "oxc/compress"],
  ["plant-js", "js.json", "terser/compress"],
] as const) {
  const planted = summarize(load(`${outDir}/${dir}/${file}`));
  const ratio = (k: string) =>
    (planted.get(k)!.median_ms / layers.get(k)!.median_ms).toFixed(2);
  const others = [...planted.keys()].filter(
    (k) => k !== key && k.split("/")[0] === key.split("/")[0],
  );
  say(
    `- Planted 2x on ${key}: that layer reads ${ratio(key)}x the baseline; the other ${key.split("/")[0]} layers read ${others.map((k) => `${k.split("/")[1]} ${ratio(k)}x`).join(", ")}.`,
  );
}

const text = lines.join("\n");
writeFileSync(`${outDir}/tables.md`, `${text}\n`);
console.log(text);
