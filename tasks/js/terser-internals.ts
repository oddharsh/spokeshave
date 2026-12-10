// terser's package exports only minify(), so the oracles load its parser, AST
// classes and scope analysis from its lib/ directly. Importing scope.js
// patches figure_out_scope onto the AST classes.
import { createRequire } from "node:module";
import { join } from "node:path";

const lib = join(
  createRequire(import.meta.url).resolve("terser/package.json"),
  "../lib",
);
const { parse } = await import(join(lib, "parse.js"));
const ast = await import(join(lib, "ast.js"));
await import(join(lib, "scope.js"));

export const terser: any = { ...ast, parse };

/** Whether terser treats `node` as a name a scope binds or a use resolves. */
export function isScopeSymbol(node: unknown): boolean {
  return (
    (node instanceof terser.AST_SymbolRef ||
      node instanceof terser.AST_SymbolDeclaration) &&
    !(node instanceof terser.AST_SymbolImportForeign) &&
    !(node instanceof terser.AST_SymbolExportForeign)
  );
}

/** A classic script, unless it only parses (or only makes sense) as a module. */
export function isModule(text: string): boolean {
  try {
    parse(text, { module: false });
  } catch {
    return true;
  }
  // terser accepts `export` in a script; shave's parser doesn't.
  return /^\s*(export|import)\s/m.test(text);
}
