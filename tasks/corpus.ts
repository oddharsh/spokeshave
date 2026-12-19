// corpus.ts: write the manifest the `shave` driver reads, from a built site.
//
//   SITE=~/noodling/site bun tasks/corpus.ts > /tmp/corpus.json
//
// Inputs are what the site's own minifiers read: the type-erased scripts and
// staged pages under .build/minify-input, the stylesheets in src/styles, and
// the staged files for JSON, SVG and XML (the build writes those once and never
// minifies them further). Files with identical bytes (the hashed copies under
// /a/) are listed once. Needs a site at or after 93f9ec808, where the build
// stopped shipping the readable .src twins this file used to read.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { Glob } from "bun";

const SITE = process.env.SITE;
if (!SITE)
  throw new Error("set SITE to the site checkout that holds .build/public");
const PUBLIC = `${SITE}/.build/public`;
const { minifiedScripts, minifiedStyles, minifyInput } = await import(
  `${SITE}/tools/lib/client-assets.ts`
);
const INPUTS = `${SITE}/${minifyInput("")}`;

type Entry = {
  rel: string;
  kind: "js" | "css" | "html" | "json" | "svg" | "xml";
  module?: boolean;
  source: string;
};
const entries: Entry[] = [];
const seen = new Set<string>();
const add = (entry: Entry) => {
  const digest = createHash("sha256")
    .update(readFileSync(entry.source))
    .digest("hex");
  if (seen.has(digest)) return;
  seen.add(digest);
  entries.push(entry);
};

for (const row of minifiedScripts())
  add({
    rel: row.file,
    kind: "js",
    module: row.module,
    source: `${SITE}/${minifyInput(row.file)}`,
  });
const scan = (pattern: string, cwd = PUBLIC) =>
  [...new Glob(pattern).scanSync({ cwd, dot: true })].sort();
for (const rel of minifiedStyles())
  add({ rel, kind: "css", source: `${SITE}/src/styles/${rel}` });
for (const rel of scan("**/*.html", INPUTS))
  add({ rel, kind: "html", source: join(INPUTS, rel) });
for (const kind of ["json", "svg", "xml"] as const)
  for (const rel of scan(`**/*.${kind}`))
    add({ rel, kind, source: `${PUBLIC}/${rel}` });

const counts = Object.groupBy(entries, (e) => e.kind);
console.error(
  Object.entries(counts)
    .map(([k, v]) => `${k} ${v!.length}`)
    .join(", "),
);
console.log(JSON.stringify(entries, null, 1));
