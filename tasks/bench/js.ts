// js.ts: time terser's layers through its AST API, and five whole pipelines
// for reference, on the corpus's JS files. Run by tasks/bench/run.ts.
//
//   bun tasks/bench/js.ts <corpus.json> <out-dir>
//
// Writes <out-dir>/js.json (nanoseconds per layer per iteration per file) and
// outputs under <out-dir>/<engine>/<variant>/<rel>. BENCH_ITERS and
// BENCH_PLANT work as in src/main.rs.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";

const REPO = new URL("../..", import.meta.url).pathname;
const SITE =
  process.env.SITE ??
  "/Users/aadharsh/noodling/site/.claude/worktrees/inspiring-ishizaka-33fbde";
const TERSER = `${REPO}node_modules/terser/lib`;
const { parse } = await import(`${TERSER}/parse.js`);
const { Compressor } = await import(`${TERSER}/compress/index.js`);
const { OutputStream } = await import(`${TERSER}/output.js`);
const { base54 } = await import(`${TERSER}/scope.js`);
const { mangle_private_properties } = await import(`${TERSER}/propmangle.js`);
const { minify_sync: terserMinify } = await import(
  `${REPO}node_modules/terser/main.js`
);
const swc = await import(`${REPO}node_modules/@swc/wasm/wasm.js`);
// oxc-minify 0.161.0 is the site's pin; this repo's node_modules has 0.159.0.
const { minifySync: oxcMinify } = await import(
  `${SITE}/node_modules/oxc-minify/index.js`
);
const esbuild = await import(
  `${SITE}/node_modules/.bun/esbuild@0.28.2/node_modules/esbuild/lib/main.js`
);

const [corpusPath, outDir] = process.argv.slice(2);
if (!corpusPath || !outDir)
  throw new Error("usage: js.ts <corpus.json> <out-dir>");
// module is what the site declares (it sets toplevel); parse_module is true when
// the file has static import/export, so it only parses as a module. run.ts adds it.
type Entry = {
  rel: string;
  kind: string;
  module?: boolean;
  parse_module: boolean;
  source: string;
};
const entries: Entry[] = JSON.parse(readFileSync(corpusPath, "utf8")).filter(
  (e: Entry) => e.kind === "js",
);
const ITERS = Number(process.env.BENCH_ITERS ?? 25);
const WARMUP = 5;
const PLANT = process.env.BENCH_PLANT;

type Layers = Record<string, number[]>;
const time = <T>(layers: Layers, key: string, f: () => T): T => {
  const start = Bun.nanoseconds();
  const value = f();
  let elapsed = Bun.nanoseconds() - start;
  if (key === PLANT) {
    const target = start + elapsed * 2;
    while (Bun.nanoseconds() < target);
    elapsed = Bun.nanoseconds() - start;
  }
  (layers[key] ??= []).push(elapsed);
  return value;
};
const timeAsync = async <T>(
  layers: Layers,
  key: string,
  f: () => Promise<T>,
): Promise<T> => {
  const start = Bun.nanoseconds();
  const value = await f();
  (layers[key] ??= []).push(Bun.nanoseconds() - start);
  return value;
};

// spokeshave's terser engine (src/engines.ts), normalized the way terser's
// minify() does (lib/minify.js at 5.51.2: defaults plus set_shorthand).
const terserOptions = (module: boolean, toplevel: boolean) => ({
  module,
  ecma: 2020,
  compress: { passes: 2, ecma: 2020, toplevel },
  mangle: { toplevel },
  format: { comments: false },
});
const mangleOptions = (module: boolean, toplevel: boolean) => ({
  cache: null,
  eval: false,
  ie8: false,
  keep_classnames: false,
  keep_fnames: false,
  module,
  nth_identifier: base54,
  properties: false,
  reserved: [],
  safari10: false,
  toplevel,
});

const terserLayers = (
  layers: Layers,
  code: string,
  module: boolean,
  toplevel: boolean,
  { compress = true, mangle = true } = {},
) => {
  const m = mangleOptions(module, toplevel);
  let ast = time(layers, "terser/parse", () =>
    parse(code, { module, ecma: 2020 }),
  );
  if (compress)
    ast = time(layers, "terser/compress", () =>
      new Compressor(
        { passes: 2, ecma: 2020, toplevel, module },
        { mangle_options: m },
      ).compress(ast),
    );
  if (mangle) {
    time(layers, "terser/scope", () => ast.figure_out_scope(m));
    ast = time(layers, "terser/mangle", () => {
      ast.compute_char_frequency(m);
      ast.mangle_names(m);
      return mangle_private_properties(ast, m);
    });
  }
  return time(layers, "terser/output", () => {
    const stream = OutputStream({ comments: false, ecma: 2020 });
    ast.print(stream);
    return stream.get();
  });
};

const oxcOptions = (module: boolean) => ({
  module,
  compress: {
    target: "esnext",
    dropDebugger: true,
    unused: true,
    joinVars: true,
    sequences: true,
    treeshake: {
      annotations: true,
      propertyReadSideEffects: "always",
      propertyWriteSideEffects: true,
      unknownGlobalSideEffects: true,
      invalidImportSideEffects: true,
    },
  },
  mangle: { toplevel: module },
  codegen: { removeWhitespace: true, legalComments: "none" },
});

const bunTranspiler = new Bun.Transpiler({
  loader: "js",
  minifyWhitespace: true,
  minify: { whitespace: true, syntax: true, identifiers: true },
} as never);

type Pipe = {
  name: string;
  run: (code: string, e: Entry) => string | Promise<string>;
};
const pipelines: Pipe[] = [
  {
    name: "oxc-npm",
    run: (code, e) => oxcMinify(e.rel, code, oxcOptions(!!e.module)).code,
  },
  {
    name: "esbuild",
    run: (code, e) =>
      esbuild
        .transformSync(code, {
          minify: true,
          target: "esnext",
          format: e.parse_module ? "esm" : undefined,
        })
        .code.trimEnd(),
  },
  {
    name: "bun-transpiler",
    run: (code) => bunTranspiler.transformSync(code).trimEnd(),
  },
  {
    name: "bun-build",
    run: async (code, e) => {
      const path = `/bench-virtual/${e.rel.replace(/[^\w.-]/g, "_")}`;
      const result = await Bun.build({
        entrypoints: [path],
        files: { [path]: code },
        minify: true,
        external: ["*"],
        format: "esm",
        target: "browser",
      });
      return (await result.outputs[0]!.text()).trimEnd();
    },
  },
  {
    name: "swc-wasm",
    run: (code, e) =>
      swc.minifySync(code, {
        module: e.parse_module,
        ecma: 2022,
        compress: { passes: 2, ecma: 2022, toplevel: !!e.module },
        mangle: { toplevel: !!e.module },
        format: { comments: false },
      }).code,
  },
  {
    name: "terser-minify",
    run: (code, e) =>
      terserMinify(code, terserOptions(e.parse_module, !!e.module)).code,
  },
];

const write = (engine: string, variant: string, rel: string, code: string) => {
  const path = `${outDir}/${engine}/${variant}/${rel}`;
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, code);
};

const files = [];
for (const e of entries) {
  const code = readFileSync(e.source, "utf8");
  const module = e.parse_module;
  const toplevel = !!e.module;
  const layers: Layers = {};
  const warm: Layers = {};
  for (let i = 0; i < WARMUP; i++) terserLayers(warm, code, module, toplevel);
  let full = "";
  for (let i = 0; i < ITERS; i++)
    full = terserLayers(layers, code, module, toplevel);
  write("terser", "full", e.rel, full);
  write(
    "terser",
    "compress",
    e.rel,
    terserLayers({}, code, module, toplevel, { mangle: false }),
  );
  write(
    "terser",
    "print",
    e.rel,
    terserLayers({}, code, module, toplevel, {
      compress: false,
      mangle: false,
    }),
  );
  for (const p of pipelines) {
    for (let i = 0; i < WARMUP; i++) await p.run(code, e);
    let out = "";
    for (let i = 0; i < ITERS; i++)
      out = await timeAsync(layers, `${p.name}/total`, async () =>
        p.run(code, e),
      );
    write(p.name, "full", e.rel, out);
  }
  console.error(`${e.rel}: ${code.length} B`);
  files.push({
    rel: e.rel,
    bytes: Buffer.byteLength(code),
    module: toplevel,
    parse_module: module,
    layers,
  });
}
writeFileSync(
  `${outDir}/js.json`,
  JSON.stringify({
    iterations: ITERS,
    warmup: WARMUP,
    plant: PLANT ?? null,
    files,
  }),
);
