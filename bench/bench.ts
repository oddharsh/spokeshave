// One parser, one corpus, one fresh process: `bun bench.ts <parser> <corpus> <mode>`.
// mode: parse | walk | scope. Prints one JSON line.
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

type Unit = { name: string; code: string; module: boolean };
const [parserName, corpusName, mode] = process.argv.slice(2) as [
  string,
  "twins" | "minified" | "census",
  string,
];
const corpus: Unit[] = JSON.parse(
  readFileSync(join(import.meta.dirname, "corpus.json"), "utf8"),
)[corpusName];

// Same walker for every ESTree-shaped tree, so a walk costs the same JS per node.
const SKIP = new Set([
  "loc",
  "range",
  "span",
  "start",
  "end",
  "comments",
  "leadingComments",
  "trailingComments",
  "extra",
  "tokens",
]);
function walkGeneric(root: any): number {
  let n = 0;
  const stack = [root];
  while (stack.length) {
    const v = stack.pop();
    if (Array.isArray(v)) {
      for (let i = 0; i < v.length; i++)
        if (v[i] && typeof v[i] === "object") stack.push(v[i]);
      continue;
    }
    if (typeof v.type === "string") n++;
    for (const k in v) {
      if (SKIP.has(k)) continue;
      const c = v[k];
      if (c && typeof c === "object") stack.push(c);
    }
  }
  return n;
}

type Run = (u: Unit) => number; // returns a node/binding count to defeat dead-code elimination
const parsers: Record<string, () => Promise<Partial<Record<string, Run>>>> = {
  async terser() {
    const lib = join(
      dirname(fileURLToPath(import.meta.resolve("terser"))),
      "lib",
    );
    const { parse } = await import(pathToFileURL(join(lib, "parse.js")).href);
    const ast = await import(pathToFileURL(join(lib, "ast.js")).href);
    await import(pathToFileURL(join(lib, "scope.js")).href);
    const p = (u: Unit) => parse(u.code, { module: u.module });
    const walk = (t: any) => {
      let n = 0;
      t.walk(new ast.TreeWalker(() => void n++));
      return n;
    };
    return {
      parse: (u) => (p(u), 1),
      walk: (u) => walk(p(u)),
      // What spokeshave's analyse() does before its own walk.
      scope: (u) => {
        const t = p(u);
        t.figure_out_scope({ module: u.module });
        return walk(t);
      },
    };
  },
  async acorn() {
    const { parse } = await import("acorn");
    const p = (u: Unit) =>
      parse(u.code, {
        ecmaVersion: "latest",
        sourceType: u.module ? "module" : "script",
        ranges: true,
      });
    const { analyze } = await import("eslint-scope");
    return {
      parse: (u) => (p(u), 1),
      walk: (u) => walkGeneric(p(u)),
      scope: (u) => {
        const t = p(u);
        const sm = analyze(t, {
          ecmaVersion: 2026,
          sourceType: u.module ? "module" : "script",
        });
        return sm.scopes.length + walkGeneric(t);
      },
    };
  },
  async meriyah() {
    const { parse } = await import("meriyah");
    const p = (u: Unit) =>
      parse(u.code, {
        sourceType: u.module ? "module" : "script",
        next: true,
        ranges: true,
      });
    return { parse: (u) => (p(u), 1), walk: (u) => walkGeneric(p(u)) };
  },
  async babel() {
    const { parse } = await import("@babel/parser");
    const p = (u: Unit) =>
      parse(u.code, { sourceType: u.module ? "module" : "script" });
    return { parse: (u) => (p(u), 1), walk: (u) => walkGeneric(p(u)) };
  },
  async "swc-core"() {
    const { parseSync } = await import("@swc/core");
    const p = (u: Unit) =>
      parseSync(u.code, {
        syntax: "ecmascript",
        isModule: u.module,
        target: "esnext",
        explicitResourceManagement: true,
      } as any);
    return { parse: (u) => (p(u), 1), walk: (u) => walkGeneric(p(u)) };
  },
  async "swc-wasm"() {
    const { parseSync } = await import("@swc/wasm");
    const p = (u: Unit) =>
      parseSync(u.code, {
        syntax: "ecmascript",
        isModule: u.module,
        target: "esnext",
        explicitResourceManagement: true,
      } as any);
    return { parse: (u) => (p(u), 1), walk: (u) => walkGeneric(p(u)) };
  },
  async oxc() {
    const { parseSync } = await import("oxc-parser");
    const p = (u: Unit) => {
      const r = parseSync(u.module ? "a.mjs" : "a.js", u.code, {
        sourceType: u.module ? "module" : "script",
      });
      if (r.errors.length) throw new Error(r.errors[0]!.message);
      return r.program; // the getter deserializes
    };
    return { parse: (u) => (p(u), 1), walk: (u) => walkGeneric(p(u)) };
  },
  async "oxc-raw"() {
    const { parseSync, rawTransferSupported } = await import("oxc-parser");
    if (!rawTransferSupported())
      throw new Error("raw transfer unsupported here");
    const p = (u: Unit) => {
      const r = parseSync(u.module ? "a.mjs" : "a.js", u.code, {
        sourceType: u.module ? "module" : "script",
        experimentalRawTransfer: true,
      } as any);
      if (r.errors.length) throw new Error(r.errors[0]!.message);
      return r.program;
    };
    return { parse: (u) => (p(u), 1), walk: (u) => walkGeneric(p(u)) };
  },
  async "swc-next"() {
    const { parseSync } = await import("@swc-next/parser");
    // throws on the first diagnostic unless errorRecovery is set
    const p = (u: Unit) =>
      parseSync(u.code, {
        sourceType: u.module ? "module" : "script",
        lang: "js",
      }).program;
    return { parse: (u) => (p(u), 1), walk: (u) => walkGeneric(p(u)) };
  },
  async yuku() {
    const { parse } = await import("yuku");
    const opts = (u: Unit, analyze: boolean) =>
      ({
        lang: "js",
        sourceType: u.module ? "module" : "script",
        analyze,
      }) as any;
    const p = (u: Unit, analyze = false) => {
      const f = parse(u.code, opts(u, analyze));
      if (f.diagnostics.some((d: any) => d.severity === "error"))
        throw new Error(f.diagnostics[0]!.message);
      return f;
    };
    return {
      // `program` is a getter; read it so the tree exists.
      parse: (u) => (p(u).program, 1),
      walk: (u) => walkGeneric(p(u).program),
      scope: (u) => {
        const f = p(u, true);
        return (
          f.bindings.length +
          f.references.length +
          f.scopes.length +
          walkGeneric(f.program)
        );
      },
    };
  },
};

const runs = await parsers[parserName]!();
const run = runs[mode];
if (!run) {
  console.log(
    JSON.stringify({
      parser: parserName,
      corpus: corpusName,
      mode,
      skipped: "mode not offered",
    }),
  );
  process.exit(0);
}
// Correctness first: every unit must parse.
const failures: string[] = [];
let count = 0;
const ok: Unit[] = [];
for (const u of corpus) {
  try {
    count += run(u);
    ok.push(u);
  } catch (e) {
    failures.push(
      `${u.name}: ${String((e as Error).message ?? e).slice(0, 120)}`,
    );
  }
}
const rounds = Number(process.env.ROUNDS ?? (corpusName === "census" ? 8 : 20));
for (let i = 0; i < 3; i++) for (const u of ok) run(u); // warm-up
const times: number[] = [];
for (let r = 0; r < rounds; r++) {
  const t0 = performance.now();
  for (const u of ok) run(u);
  times.push(performance.now() - t0);
}
times.sort((a, b) => a - b);
const bytes = ok.reduce((s, u) => s + u.code.length, 0);
const median = times[times.length >> 1]!;
console.log(
  JSON.stringify({
    parser: parserName,
    corpus: corpusName,
    mode,
    units: ok.length,
    failed: failures.length,
    failures: failures.slice(0, 5),
    count,
    median_ms: +median.toFixed(2),
    min_ms: +times[0]!.toFixed(2),
    mb_s: +(bytes / 1e6 / (median / 1e3)).toFixed(1),
    rss_mb: Math.round(process.memoryUsage().rss / 1e6),
  }),
);
