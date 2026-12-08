// Gather three corpora from a built aadhar.sh checkout into corpus.json:
//   twins     the readable source of every script the site minifies
//   minified  the same scripts through the site's oxc settings, which is what rename.ts parses
//   census    every script unit classes.ts reads from the staged tree (step 5e)
// `bun corpus.ts <site checkout>`, after `bun run build` there.
import { readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { transformSync } from "amaro";

const site = resolve(process.argv[2] ?? "../../site");
const { minifiedScripts } = await import(`${site}/tools/lib/client-assets.ts`);
const { censusFile } = await import(`${site}/tools/lib/class-names.ts`);
const { minifyJavaScript, OXC_MINIFY_OPTIONS } = await import(
  `${site}/tools/lib/oxc-minify-options.ts`
);

type Unit = { name: string; code: string; module: boolean };
const B = `${site}/.build`;
const twins: Unit[] = [],
  minified: Unit[] = [],
  census: Unit[] = [];
for (const r of minifiedScripts()) {
  const code = readFileSync(`${B}/public${r.twin}`, "utf8");
  twins.push({ name: r.file, code, module: r.module });
  const options = {
    ...OXC_MINIFY_OPTIONS,
    module: r.module,
    mangle: { toplevel: r.module },
  };
  minified.push({
    name: r.file,
    code: minifyJavaScript(r.file, code, options),
    module: r.module,
  });
}
const SCRIPT = /<script([^>]*)>([\s\S]*?)<\/script>/g;
const JSON_SCRIPT = /application\/(ld\+)?json|importmap|speculationrules/;
const files = (readdirSync(B, { recursive: true }) as string[])
  .filter(censusFile)
  .filter((r) => !r.startsWith("worker/"));
for (const rel of files.sort()) {
  const full = `${B}/${rel}`;
  if (!statSync(full).isFile()) continue;
  const text = readFileSync(full, "utf8");
  if (rel.endsWith(".ts"))
    census.push({
      name: rel,
      code: transformSync(text, { mode: "strip-only" }).code,
      module: true,
    });
  else if (/\.(js|mjs)$/.test(rel))
    census.push({ name: rel, code: text, module: true });
  else if (/\.(html|svg)$/.test(rel))
    for (const s of text.matchAll(SCRIPT))
      if (!JSON_SCRIPT.test(s[1]!) && s[2]!.trim())
        census.push({
          name: `${rel}#${s.index}`,
          code: s[2]!,
          module: /type=["']?module/.test(s[1]!),
        });
}
const kb = (u: Unit[]) =>
  (u.reduce((s, x) => s + x.code.length, 0) / 1024).toFixed(0);
console.log(
  `twins ${twins.length} (${kb(twins)} KB), minified ${minified.length} (${kb(minified)} KB), census ${census.length} (${kb(census)} KB)`,
);
writeFileSync(
  `${import.meta.dir}/corpus.json`,
  JSON.stringify({ twins, minified, census }),
);
