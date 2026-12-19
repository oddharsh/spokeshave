// Hold shave's full JS pipeline (compress, mangle, print) to spokeshave's vm
// oracle, which runs the source and the output against recording stubs and
// compares what each does to the outside world. Then bytes, brotli q11,
// against shave with compression off and terser's defaults.
//
// Control: the first `&&` in each output becomes `||`. The vm oracle only sees
// paths the stubs drive, so it can't catch every planted change; the count of
// caught plants is its measured reach.
//
// A file the manifest gives a pick (tasks/js/pick.ts) is minified with it, as
// the driver replays it.
//
//   cargo build --release -p shave_ecma_minifier --example minify_ecma -p shave_ecma_mangler --example mangle
//   bun tasks/js/compress.ts tasks/corpus/corpus.json

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { brotliCompressSync, constants } from "node:zlib";
import { minify } from "terser";
import { compare } from "../../src/oracle.ts";
import { isModule } from "./terser-internals.ts";

const examples = join(import.meta.dir, "../../target/release/examples");
const brotli = (text: string) =>
  brotliCompressSync(text, {
    params: {
      [constants.BROTLI_PARAM_QUALITY]: 11,
      [constants.BROTLI_PARAM_SIZE_HINT]: text.length,
    },
  }).length;

function run(
  example: string,
  path: string,
  module: boolean,
  variant = 0,
): { code: string; micros: number } | { refused: string } {
  const result = Bun.spawnSync([
    join(examples, example),
    path,
    module ? "module" : "script",
    ...(variant ? [String(variant)] : []),
  ]);
  const stderr = result.stderr.toString().trim();
  if (result.exitCode === 3) return { refused: stderr };
  if (result.exitCode !== 0) throw new Error(`${example}: ${stderr}`);
  return { code: result.stdout.toString(), micros: Number.parseInt(stderr) };
}

type Entry = {
  rel: string;
  kind: string;
  source: string;
  pick?: { variant: number };
};
const manifest: Entry[] = JSON.parse(readFileSync(process.argv[2]!, "utf8"));
let failed = 0;
let caught = 0;
let tried = 0;
const sum = { mangled: 0, compressed: 0, terser: 0, micros: 0 };
for (const entry of manifest.filter((e) => e.kind === "js")) {
  const source = readFileSync(entry.source, "utf8");
  const module = isModule(source);
  const kind = module ? "module" : "script";
  const out = run("minify_ecma", entry.source, module, entry.pick?.variant);
  if ("refused" in out) {
    console.log(`skip ${entry.rel}: ${out.refused}`);
    continue;
  }
  const verdict = await compare(
    { code: source, kind },
    { code: out.code, kind },
  );
  if (verdict.kind !== "same") {
    failed++;
    console.log(
      `FAIL ${entry.rel}: vm oracle ${JSON.stringify(verdict).slice(0, 300)}`,
    );
    continue;
  }
  const planted = out.code.replace("&&", "||");
  if (planted !== out.code) {
    tried++;
    if (
      (await compare({ code: source, kind }, { code: planted, kind })).kind !==
      "same"
    )
      caught++;
  }
  const mangled = run("mangle", entry.source, module);
  if ("refused" in mangled) throw new Error("mangle refused what minify took");
  const terser = (await minify(source, { module, format: { comments: false } }))
    .code!;
  const row = {
    mangled: brotli(mangled.code),
    compressed: brotli(out.code),
    terser: brotli(terser),
  };
  sum.mangled += row.mangled;
  sum.compressed += row.compressed;
  sum.terser += row.terser;
  sum.micros += out.micros;
  console.log(
    `ok   ${entry.rel.padEnd(22)} mangle-only ${row.mangled}, shave ${row.compressed} (${row.compressed - row.mangled}), terser ${row.terser} (${row.compressed - row.terser} vs terser)`,
  );
}
console.log(
  `\n${failed} failed; planted && to || caught ${caught}/${tried}\nbrotli q11 sums: shave mangle-only ${sum.mangled}, shave ${sum.compressed} (${sum.compressed - sum.mangled}), terser ${sum.terser}; shave is ${sum.compressed - sum.terser} B vs terser; ${(sum.micros / 1000).toFixed(1)} ms`,
);
process.exit(failed === 0 ? 0 : 1);
