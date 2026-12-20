// Train only the pages still tied or larger after encoding. The input is the
// site's markup after inline transforms, before the deploy banner.
import { join } from "node:path";
import { mkdtempSync, rmSync, writeFileSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { brotliCompressSync, constants } from "node:zlib";
import type { Entry } from "./oracle/types.ts";

const [manifest, destination, ...names] = process.argv.slice(2);
if (!manifest || !destination || !names.length)
  throw new Error(
    "usage: bun tasks/pick-pages.ts after-inline.json picks.json page.html ...",
  );
const rows: (Entry & { pick?: object })[] = JSON.parse(
  readFileSync(manifest, "utf8"),
);
const tmp = mkdtempSync(join(tmpdir(), "shave-pages-"));
try {
  const input = join(tmp, "pages.json");
  const driver = join(import.meta.dir, "../target/release/examples/site");
  for (const name of names) {
    const page = rows.find((e) => e.kind === "html" && e.rel === name);
    if (!page) throw new Error("unknown page " + name);
    const banner = `<!-- minified at deploy; readable source: /${name.replace(/\.html$/, ".src.html")} -->\n`;
    const source = readFileSync(page.source, "utf8");
    // Only propose names here. The native parser decides what can be quoted.
    const keys = new Set(
      Array.from(source.matchAll(/\s([\w:-]+)=/g), (m) => m[1]!),
    );
    const selected: string[] = [];
    let best = Infinity;
    for (let depth = 0; depth < 5 && keys.size; depth++) {
      const choices = ["", ...keys];
      writeFileSync(
        input,
        JSON.stringify(
          choices.map((key, i) => ({
            ...page,
            rel: String(i),
            pick: { quote_attributes: key ? [...selected, key] : selected },
          })),
        ),
      );
      const run = Bun.spawnSync([driver, input, tmp]);
      if (!run.success) throw new Error(run.stderr.toString());
      let winner = "";
      for (const [i, key] of choices.entries()) {
        const bytes = Buffer.from(
          banner + readFileSync(join(tmp, String(i)), "utf8"),
        );
        const size = brotliCompressSync(bytes, {
          params: {
            [constants.BROTLI_PARAM_QUALITY]: 11,
            [constants.BROTLI_PARAM_LGWIN]: 16,
            [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length,
          },
        }).length;
        if (size < best) {
          best = size;
          winner = key;
        }
      }
      if (!winner) break;
      keys.delete(winner);
      selected.push(winner);
    }
    page.pick = { quote_attributes: selected };
  }
  writeFileSync(destination, JSON.stringify(rows, null, 1) + "\n", {
    flag: "wx",
  });
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
