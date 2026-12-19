// frontier.ts: run every rival minifier over the CSS, SVG and XML corpus files,
// check each output with that kind's oracle, and freeze the sizes. The
// frontier for a file is the smallest output that passes; tasks/eval.ts scores
// shave against it.
//
//   cd tasks/frontier && bun install
//   bun tasks/frontier/frontier.ts            # writes tasks/frontier/frontier.json
//   bun tasks/frontier/frontier.ts --check    # fails if a rerun differs from it
//
// The rivals are pinned in this folder's package.json, apart from the repo's,
// as bench/ keeps its parsers. CSS rivals other than Lightning get the sheet
// with @custom-media already resolved by the site's own call, since shave
// resolves it and they don't: all of them then emit the same semantics.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { minify as csso } from "csso";
import { transformSync } from "esbuild";
import minifyXml, { defaultOptions as xmlDefaults } from "minify-xml";
import { type Config as SvgoConfig, optimize } from "svgo";
import { brotli } from "../js/permute.ts";
import type { Entry, OracleModule } from "../oracle/types.ts";

const ROOT = join(import.meta.dir, "../..");
const FROZEN = join(import.meta.dir, "frontier.json");
const KINDS = ["css", "svg", "xml"] as const;
type Kind = (typeof KINDS)[number];

const SITE =
  process.env.SITE ??
  "/Users/aadharsh/noodling/site/.claude/worktrees/inspiring-ishizaka-33fbde";
const { parseCss } = (await import(`${SITE}/tools/lib/css-parse.ts`)) as {
  parseCss: (
    filename: string,
    text: string,
    options: { minify: boolean },
  ) => string;
};
const cssName = (rel: string) => `src/styles/${rel}`;

const resolved = (source: string, entry: Entry) =>
  parseCss(cssName(entry.rel), source, { minify: false });
// The browsers the site supports, so esbuild keeps oklch() instead of
// lowering it to hex, which changes the color.
const MODERN = ["chrome120", "edge120", "firefox121", "safari17"];
// svgo's defaults rename ids (pages link to icons.svg#name from outside the
// file) and drop attributes it thinks are defaults (bimi.svg must keep
// version="1.2" baseProfile="tiny-ps"); the -safe variant turns both off.
const SVGO_SAFE = {
  multipass: true,
  plugins: [
    {
      name: "preset-default",
      params: {
        overrides: {
          cleanupIds: false,
          removeUnknownsAndDefaults: false,
          removeDeprecatedAttrs: false,
          sortDefsChildren: false,
        },
      },
    },
  ],
} satisfies SvgoConfig;
// minify-xml drops xmlns:atom from feeds that use atom:link, and renames
// prefixes; the -safe variant keeps namespaces as written.
const XML_SAFE = {
  ...xmlDefaults,
  removeUnusedNamespaces: false,
  removeUnusedDefaultNamespace: false,
  shortenNamespaces: false,
};

// Each rival is a name and a function from (source, entry) to output. Defaults
// stay in beside each -safe variant, so the file shows what each setting costs.
const RIVALS: Record<
  Kind,
  Record<string, (source: string, entry: Entry) => string>
> = {
  css: {
    lightningcss: (source, entry) =>
      parseCss(cssName(entry.rel), source, { minify: true }),
    csso: (source, entry) => csso(resolved(source, entry)).css,
    // Restructuring moves rules across the sheet, which the oracle can't
    // prove safe because it compares rule order.
    "csso-safe": (source, entry) =>
      csso(resolved(source, entry), { restructure: false }).css,
    esbuild: (source, entry) =>
      transformSync(resolved(source, entry), { loader: "css", minify: true })
        .code,
    "esbuild-safe": (source, entry) =>
      transformSync(resolved(source, entry), {
        loader: "css",
        minify: true,
        target: MODERN,
      }).code,
  },
  svg: {
    svgo: (source) => optimize(source).data,
    "svgo-safe": (source) => optimize(source, SVGO_SAFE).data,
    "minify-xml": (source) => minifyXml(source),
    "minify-xml-safe": (source) => minifyXml(source, XML_SAFE),
  },
  xml: {
    "minify-xml": (source) => minifyXml(source),
    "minify-xml-safe": (source) => minifyXml(source, XML_SAFE),
  },
};

const VERSIONS = Object.fromEntries(
  ["csso", "esbuild", "lightningcss", "minify-xml", "svgo"].map((name) => [
    name,
    JSON.parse(
      readFileSync(
        join(import.meta.dir, "node_modules", name, "package.json"),
        "utf8",
      ),
    ).version,
  ]),
);

export type Run = { raw: number; brotli: number; ok: boolean; reason?: string };
export type Frontier = {
  versions: Record<string, string>;
  files: Record<
    string,
    {
      kind: Kind;
      source: { raw: number; brotli: number };
      rivals: Record<string, Run>;
    }
  >;
};

const entries = (
  JSON.parse(
    readFileSync(join(ROOT, "tasks/corpus/corpus.json"), "utf8"),
  ) as (Entry & { set: string })[]
).filter((e): e is Entry & { set: string; kind: Kind } =>
  (KINDS as readonly string[]).includes(e.kind),
);
const oracles: Record<Kind, OracleModule> = {
  css: (await import("../oracle/css.ts")).default,
  svg: (await import("../oracle/xml.ts")).default,
  xml: (await import("../oracle/xml.ts")).default,
};

const out: Frontier = { versions: VERSIONS, files: {} };
for (const entry of entries) {
  const source = readFileSync(join(ROOT, entry.source), "utf8");
  const rivals: Record<string, Run> = {};
  for (const [name, run] of Object.entries(RIVALS[entry.kind])) {
    let output: string;
    try {
      output = run(source, entry);
    } catch (error) {
      rivals[name] = {
        raw: 0,
        brotli: 0,
        ok: false,
        reason: `threw: ${(error as Error).message.split("\n")[0]}`,
      };
      continue;
    }
    const verdict = await oracles[entry.kind].check(source, output, entry);
    rivals[name] = {
      raw: Buffer.byteLength(output),
      brotli: brotli(output),
      ok: verdict.ok,
      ...(verdict.ok ? {} : { reason: verdict.reason.slice(0, 200) }),
    };
  }
  out.files[entry.rel] = {
    kind: entry.kind,
    source: { raw: Buffer.byteLength(source), brotli: brotli(source) },
    rivals,
  };
}

const text = JSON.stringify(out, null, 2) + "\n";
if (process.argv.includes("--check")) {
  if (readFileSync(FROZEN, "utf8") !== text) {
    console.error(
      "frontier.json differs from a fresh run; rerun without --check and review the diff",
    );
    process.exit(1);
  }
  console.log("frontier.json matches a fresh run");
} else {
  writeFileSync(FROZEN, text);
  for (const kind of KINDS) {
    const files = Object.values(out.files).filter((f) => f.kind === kind);
    const names = Object.keys(RIVALS[kind]);
    for (const name of names) {
      const runs = files.map((f) => f.rivals[name]!);
      const passed = runs.filter((r) => r.ok);
      console.log(
        `${kind.padEnd(4)} ${name.padEnd(15)} ${passed.length}/${runs.length} pass, brotli of passing ${passed.reduce((s, r) => s + r.brotli, 0)}`,
      );
    }
  }
}
