// Check src/yuku-ast.ts against terser: for every declared name in the census
// corpus, compare the def flags classes.ts reads (global, export, undeclared)
// and the counts of declarations and references. Run it after a yuku bump.
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
const Y = await import("../src/yuku-ast.ts");
const lib = join(dirname(fileURLToPath(import.meta.resolve("terser"))), "lib");
const { parse } = await import(pathToFileURL(join(lib, "parse.js")).href);
const A = await import(pathToFileURL(join(lib, "ast.js")).href);
await import(pathToFileURL(join(lib, "scope.js")).href);
const { census } = JSON.parse(
  readFileSync(join(import.meta.dir, "corpus.json"), "utf8"),
);
const sig = (d: any) =>
  `g${+!!d.global} e${+!!d.export} u${+!!d.undeclared} o${d.orig.length} r${d.references.length}`;
let same = 0,
  diff = 0,
  shown = 0,
  globalsT = 0,
  globalsY = 0;
for (const u of census) {
  const collect = (tree: any, W: any, Sym: any) => {
    const m = new Map<string, string>();
    tree.walk(
      new W((n: any) => {
        if (n instanceof Sym && n.thedef && !n.thedef.undeclared) {
          const d = n.thedef,
            o = d.orig[0];
          m.set(`${d.name}@${o?.start?.pos}`, sig(d));
        }
      }),
    );
    return m;
  };
  let t: any;
  try {
    t = parse(u.code, { module: u.module });
    t.figure_out_scope({ module: u.module });
  } catch {
    continue;
  }
  const y = Y.parse(u.code, { module: u.module });
  const a = collect(t, A.TreeWalker, A.AST_Symbol),
    b = collect(y, Y.TreeWalker, Y.AST_Symbol);
  for (const [k, v] of a) {
    if (v.startsWith("g1")) globalsT++;
    if (b.get(k)?.startsWith("g1")) globalsY++;
    if (b.get(k) === v) same++;
    else {
      diff++;
      if (shown++ < 12) console.log(u.name, k, "terser", v, "yuku", b.get(k));
    }
  }
}
console.log({ same, diff, globalsT, globalsY });
