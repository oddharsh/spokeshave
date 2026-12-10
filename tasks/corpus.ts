// corpus.ts: write the manifest the `shave` driver reads, from a built site.
//
//   SITE=~/noodling/site bun tasks/corpus.ts > /tmp/corpus.json
//
// Inputs are what the site's own minifiers read: the readable .src twins for
// JS, CSS and HTML, and the staged files for JSON, SVG and XML (the build
// writes those once and never minifies them further). Files with identical
// bytes (the hashed copies under /a/) are listed once.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { Glob } from "bun";

const SITE = process.env.SITE;
if (!SITE)
  throw new Error("set SITE to the site checkout that holds .build/public");
const PUBLIC = `${SITE}/.build/public`;
const { minifiedScripts } = await import(`${SITE}/tools/lib/client-assets.ts`);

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
    source: `${PUBLIC}${row.twin}`,
  });
const scan = (pattern: string) =>
  [...new Glob(pattern).scanSync({ cwd: PUBLIC, dot: true })].sort();
for (const twin of scan("**/*.src.css"))
  add({
    rel: twin.replace(".src.css", ".css"),
    kind: "css",
    source: `${PUBLIC}/${twin}`,
  });
for (const twin of scan("**/*.src.html"))
  add({
    rel: twin.replace(".src.html", ".html"),
    kind: "html",
    source: `${PUBLIC}/${twin}`,
  });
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
