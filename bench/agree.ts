// Does yuku's semantic model partition identifier offsets into bindings the
// way terser's figure_out_scope does? Compares, per file, the set of bindings
// each tool sees as {sorted occurrence offsets}, undeclared globals excluded.
// `bun agree.ts [minified|twins|census]`
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parse as yparse } from "yuku";

const lib = join(dirname(fileURLToPath(import.meta.resolve("terser"))), "lib");
const { parse } = await import(pathToFileURL(join(lib, "parse.js")).href);
const ast = await import(pathToFileURL(join(lib, "ast.js")).href);
await import(pathToFileURL(join(lib, "scope.js")).href);
type Unit = { name: string; code: string; module: boolean };
const corpusName = process.argv[2] ?? "minified";
const corpus = JSON.parse(
  readFileSync(join(import.meta.dirname, "corpus.json"), "utf8"),
)[corpusName] as Unit[];

function terserGroups(u: Unit): Map<string, string> {
  const t = parse(u.code, { module: u.module });
  t.figure_out_scope({ module: u.module });
  const by = new Map<any, number[]>();
  const names = new Map<any, string>();
  t.walk(
    new ast.TreeWalker((node: any) => {
      if (
        !(node instanceof ast.AST_Symbol) ||
        typeof node.name !== "string" ||
        !node.start
      )
        return;
      const def = node.definition?.();
      if (!def || def.undeclared) return;
      // terser keeps no offset for a name spelled differently from its node
      if (
        u.code.slice(node.start.pos, node.start.pos + node.name.length) !==
        node.name
      )
        return;
      (by.get(def) ?? by.set(def, []).get(def)!).push(node.start.pos);
      names.set(def, node.name);
    }),
  );
  return new Map(
    [...by].map(([d, o]) => [
      [...new Set(o)].sort((a, b) => a - b).join(","),
      names.get(d)!,
    ]),
  );
}

function yukuGroups(u: Unit): Map<string, string> {
  const f = yparse(u.code, {
    lang: "js",
    sourceType: u.module ? "module" : "script",
    analyze: true,
  } as any);
  const out = new Map<string, string>();
  for (const b of f.bindings) {
    const o = [
      ...b.declarations.map((n: any) => n.start),
      ...b.references.map((r: any) => r.node.start),
    ];
    out.set([...new Set(o)].sort((a, b) => a - b).join(","), b.name);
  }
  return out;
}

let same = 0;
for (const u of corpus) {
  const a = terserGroups(u),
    b = yukuGroups(u);
  const onlyT = [...a].filter(([k]) => !b.has(k)),
    onlyY = [...b].filter(([k]) => !a.has(k));
  if (!onlyT.length && !onlyY.length) {
    same++;
    continue;
  }
  console.log(
    `${u.name}: terser ${a.size} bindings, yuku ${b.size}; ${onlyT.length} only in terser, ${onlyY.length} only in yuku`,
  );
  for (const [k, n] of onlyT.slice(0, 3))
    console.log(
      `   terser-only ${n} @ ${k.slice(0, 60)}  ${JSON.stringify(u.code.slice(+k.split(",")[0]! - 15, +k.split(",")[0]! + 15))}`,
    );
  for (const [k, n] of onlyY.slice(0, 3))
    console.log(
      `   yuku-only   ${n} @ ${k.slice(0, 60)}  ${JSON.stringify(u.code.slice(+k.split(",")[0]! - 15, +k.split(",")[0]! + 15))}`,
    );
}
console.log(
  `${corpusName}: ${same} of ${corpus.length} files partition identically`,
);
