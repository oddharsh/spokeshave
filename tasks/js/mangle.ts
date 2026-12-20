// Hold shave's mangler to alpha-equivalence: the output may differ from the
// source only in the names of local bindings.
//
// 1. Structure: acorn's tree of the output equals the source's, with every
//    binding-position Identifier's name blanked. Property names, keys and the
//    module-side names of imports and exports keep their text.
// 2. Binding: terser's scope analysis labels each identifier, in walk order,
//    with its symbol's first-appearance number or "global:<name>". Both files
//    must give the same labels, so no rename captured or escaped a name.
// 3. Control: `collide` gives every renamed identifier one name; it must fail.
//
// Then bytes, brotli q11, against terser with compress off, mangle on and off.
//
//   cargo build --release -p shave_ecma_mangler --example mangle
//   bun tasks/js/mangle.ts ~/noodling/shave-corpus/corpus.json [extra.js...]

import { createRequire } from "node:module";
import { readFileSync, writeFileSync, mkdtempSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { brotliCompressSync, constants } from "node:zlib";
import { minify } from "terser";
import { isModule, isScopeSymbol, terser } from "./terser-internals.ts";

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
const binary = join(import.meta.dir, "../../target/release/examples/mangle");
const dir = mkdtempSync(join(tmpdir(), "shave-mangle-"));
class Refused extends Error {}

function shave(
  path: string,
  module: boolean,
  plant = false,
): { code: string; micros: number } {
  const run = Bun.spawnSync([
    binary,
    path,
    module ? "module" : "script",
    ...(plant ? ["collide"] : []),
  ]);
  if (run.exitCode === 3) throw new Refused(run.stderr.toString().trim());
  if (run.exitCode !== 0) throw new Error(run.stderr.toString().trim());
  return {
    code: run.stdout.toString(),
    micros: Number.parseInt(run.stderr.toString()),
  };
}

/** Keys whose Identifier is a name some other code sees, not a binding. */
function keepsName(parent: any, key: string): boolean {
  if (parent.type === "MemberExpression")
    return key === "property" && !parent.computed;
  if (parent.type === "Property") return key === "key" && !parent.computed;
  if (parent.type === "ImportSpecifier") return key === "imported";
  if (parent.type === "ExportSpecifier") return key === "exported";
  if (parent.type === "ExportAllDeclaration" || parent.type === "MetaProperty")
    return true;
  return false;
}

const DROP = new Set(["start", "end", "loc", "range", "raw", "shorthand"]);
function structure(node: any, parent: any = null, key = ""): unknown {
  if (typeof node === "bigint") return `${node}n`;
  if (node instanceof RegExp) return String(node);
  if (Array.isArray(node)) return node.map((n) => structure(n, parent, key));
  if (node === null || typeof node !== "object") return node;
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(node))
    if (!DROP.has(k)) out[k] = structure(v, node, k);
  if (node.type === "Identifier" && parent && !keepsName(parent, key))
    out.name = "_";
  return out;
}

function labels(text: string, module: boolean): string[] {
  const ast = terser.parse(text, { module });
  ast.figure_out_scope({ module });
  const ids = new Map<unknown, number>();
  const out: string[] = [];
  ast.walk(
    new terser.TreeWalker((node: any) => {
      if (!isScopeSymbol(node)) return;
      const def = node.thedef ?? node.definition?.();
      // Globals, and a script's top-level names, must keep their text. terser
      // marks a module's top-level names global too, but they're module-local.
      if (!def || def.undeclared || (def.global && !module)) {
        out.push(`global:${node.name}`);
        return;
      }
      if (!ids.has(def)) ids.set(def, ids.size);
      out.push(String(ids.get(def)));
    }),
  );
  return out;
}

function problem(
  source: string,
  output: string,
  module: boolean,
): string | null {
  const sourceType = module ? "module" : "script";
  let want: string;
  let got: string;
  try {
    want = JSON.stringify(
      structure(acorn.parse(source, { ecmaVersion: "latest", sourceType })),
    );
    got = JSON.stringify(
      structure(acorn.parse(output, { ecmaVersion: "latest", sourceType })),
    );
  } catch (error) {
    return `acorn rejects the output: ${(error as Error).message}`;
  }
  if (want !== got) {
    let i = 0;
    while (want[i] === got[i]) i++;
    return `structure differs: ...${want.slice(Math.max(0, i - 60), i + 60)}`;
  }
  const a = labels(source, module);
  const b = labels(output, module);
  if (a.length !== b.length)
    return `binding: ${a.length} vs ${b.length} identifiers`;
  const at = a.findIndex((label, i) => label !== b[i]);
  return at === -1
    ? null
    : `binding differs at identifier ${at}: ${a[at]} vs ${b[at]}`;
}

const brotli = (text: string) =>
  brotliCompressSync(text, {
    params: {
      [constants.BROTLI_PARAM_QUALITY]: 11,
      [constants.BROTLI_PARAM_SIZE_HINT]: text.length,
    },
  }).length;

type Entry = { rel: string; kind: string; source: string; module: boolean };
const manifest: Entry[] = JSON.parse(readFileSync(process.argv[2]!, "utf8"));
const files = manifest
  .filter((e) => e.kind === "js")
  .map((e) => ({ rel: e.rel, path: e.source, corpus: true, module: e.module }));
// An extra file has no declared kind, so its text decides.
for (const extra of process.argv.slice(3))
  files.push({
    rel: extra,
    path: extra,
    corpus: false,
    module: isModule(readFileSync(extra, "utf8")),
  });

let failed = 0;
let caught = 0;
let tried = 0;
const totals = {
  shavePlain: 0,
  shaveMangled: 0,
  terserPlain: 0,
  terserMangled: 0,
  micros: 0,
};
for (const { rel, path, corpus, module } of files) {
  const source = readFileSync(path, "utf8");
  let out: { code: string; micros: number };
  try {
    out = shave(path, module);
  } catch (error) {
    if (error instanceof Refused) {
      console.log(`skip ${rel}: ${error.message}`);
      continue;
    }
    failed++;
    console.log(`FAIL ${rel}: ${(error as Error).message}`);
    continue;
  }
  const found = problem(source, out.code, module);
  const planted = shave(path, module, true).code;
  if (planted !== out.code) {
    tried++;
    if (problem(source, planted, module)) caught++;
  }
  if (found) {
    failed++;
    console.log(`FAIL ${rel}: ${found}`);
    continue;
  }
  if (!corpus) {
    console.log(`ok   ${rel}`);
    continue;
  }
  const plainPath = join(dir, "plain.js");
  writeFileSync(plainPath, source);
  const shavePlain = brotli(
    Bun.spawnSync([
      join(import.meta.dir, "../../target/release/examples/roundtrip"),
      plainPath,
      module ? "module" : "script",
    ]).stdout.toString(),
  );
  const options = {
    module,
    compress: false,
    format: { comments: false },
  } as const;
  const terserPlain = brotli(
    (await minify(source, { ...options, mangle: false })).code!,
  );
  const terserMangled = brotli(
    (await minify(source, { ...options, mangle: true })).code!,
  );
  const shaveMangled = brotli(out.code);
  totals.shavePlain += shavePlain;
  totals.shaveMangled += shaveMangled;
  totals.terserPlain += terserPlain;
  totals.terserMangled += terserMangled;
  totals.micros += out.micros;
  console.log(
    `ok   ${rel.padEnd(22)} shave ${shavePlain} -> ${shaveMangled} (${shaveMangled - shavePlain}), terser ${terserPlain} -> ${terserMangled} (${terserMangled - terserPlain})`,
  );
}
const t = totals;
console.log(
  `\n${failed} failed; control caught ${caught}/${tried}\nbrotli q11 sums: shave ${t.shavePlain} -> ${t.shaveMangled} (${t.shaveMangled - t.shavePlain} B); terser ${t.terserPlain} -> ${t.terserMangled} (${t.terserMangled - t.terserPlain} B); shave parse+scope+mangle+print ${(t.micros / 1000).toFixed(1)} ms over the files`,
);
process.exit(failed === 0 && caught === tried && tried > 0 ? 0 : 1);
