// JS: spokeshave's vm oracle (src/oracle.ts), the same check `minify:pick` runs.
// reference = what the site ships before its brotli renamer: each file's
// committed pick in the site's config/minify-picks.json, replayed with
// runPipeline. The renamer's map is not applied, so this reference runs
// about 0.5% above the shipped bytes (95,016 B with renames, 2026-12-07).
import { readFileSync } from "node:fs";
import { runPipeline } from "../../src/index.ts";
import { compare, parsesAsScript } from "../../src/oracle.ts";
import type { OracleModule } from "./types.ts";

const SITE =
  process.env.SITE ??
  "/Users/aadharsh/noodling/site/.claude/worktrees/inspiring-ishizaka-33fbde";
const picks: Record<string, { pipeline: string }> = JSON.parse(
  readFileSync(`${SITE}/config/minify-picks.json`, "utf8"),
);
const kindOf = (source: string, module: boolean | undefined) =>
  module || !parsesAsScript(source) ? "module" : "script";

export default {
  reference: (source, entry) => {
    const pick = picks[entry.rel];
    if (!pick) throw new Error(`${entry.rel}: no committed pick`);
    const declared = entry.module ? "module" : "script";
    return runPipeline(pick.pipeline.split(">") as never, source, {
      filename: entry.rel,
      kind: declared,
      toplevel: entry.module,
    });
  },
  check: async (source, output, entry) => {
    const kind = kindOf(source, entry.module);
    const verdict = await compare(
      { code: source, kind },
      { code: output, kind },
    );
    return verdict.kind === "same"
      ? { ok: true }
      : { ok: false, reason: `vm oracle: ${verdict.kind}` };
  },
} satisfies OracleModule;
