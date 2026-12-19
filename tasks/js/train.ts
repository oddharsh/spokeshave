// Offline only. Keep the existing best seed as a candidate, then try distinct
// compressor outputs. The native runner verifies the final allocation.
import { join } from "node:path";
import {
  applyRenames,
  shuffleNames,
  renameForBrotli,
  renamedBindings,
  assertMatchingBindings,
} from "../../src/rename.ts";
import { brotli, STARTS } from "./permute.ts";
import type { Entry } from "../oracle/types.ts";

type Candidate = {
  code: string;
  source_hash: number;
  names: [string, number[]][];
};
type Plan = {
  variant?: number;
  seed?: number;
  compact_expressions?: boolean;
  allocation?: { source_hash: number; names: string[] };
};
const binary = join(import.meta.dir, "../../target/release/examples/train_js");
const {
  file: entry,
  publicDir,
  wire: refine,
}: {
  file: Entry & { pick?: Plan };
  publicDir?: string;
  wire?: boolean;
} = JSON.parse(await Bun.stdin.text());
const source = await Bun.file(entry.source).text();
const options = {
  module: !!entry.module,
  toplevel: !!entry.module,
  pinAfter: ["--"],
};
function candidate(variant: number, seed: number, plan: Plan = {}) {
  const input = JSON.stringify({
    source,
    module: options.module,
    pick: { variant, seed, ...plan },
  });
  const result = Bun.spawnSync([binary], { stdin: Buffer.from(input) });
  if (!result.success) throw new Error(result.stderr.toString());
  const data: Candidate = JSON.parse(result.stdout.toString());
  return { variant, seed, plan, data, size: brotli(data.code) };
}
// The site's property planner reserves every --word, including prefix
// decrements. Compare before CSS mangling, while property names are long.
const site = process.env.SITE;
let preservesTokens = (_text: string) => true;
if (source.includes("--")) {
  if (!site) throw new Error("set SITE to the built site for CSS token checks");
  const { readPicks, replayPick, dashTokens } = await import(
    join(site, "tools/lib/minify-picks.ts")
  );
  const { minifyInput } = await import(
    join(site, "tools/lib/client-assets.ts")
  );
  const tokens = (text: string) => [...dashTokens(text)].sort().join(" ");
  const pick = readPicks(join(site, "config/minify-picks.json"))[entry.rel];
  const input = await Bun.file(join(site, minifyInput(entry.rel))).text();
  const reserved = tokens(
    await replayPick(pick, input, {
      filename: entry.rel,
      module: options.module,
    }),
  );
  preservesTokens = (text) => tokens(text) === reserved;
}
const accepts = (c: Candidate) => preservesTokens(c.code);
async function train() {
  const baseline = candidate(0, entry.pick?.seed ?? 0);
  const seen = new Set<string>();
  const variants = [];
  for (let seed = 0; seed < STARTS; seed++) {
    for (let i = 0; i < 32; i++) {
      const c = candidate(i, seed);
      if (seen.has(c.data.code) || !accepts(c.data)) continue;
      seen.add(c.data.code);
      variants.push(c);
    }
    if (variants.length) break;
  }
  variants.sort((a, b) => a.size - b.size);
  const original = accepts(baseline.data) ? baseline : variants[0];
  if (!original)
    throw new Error(`${entry.rel}: no allocation preserved CSS tokens`);
  let winner = original,
    code = original.data.code,
    size = original.size;
  seen.clear();
  for (const c of [original, ...variants.slice(0, 3)]) {
    if (seen.has(c.data.code)) continue;
    seen.add(c.data.code);
    const r = renameForBrotli(c.data.code, options);
    const n = brotli(r.code);
    if (n < size) {
      winner = c;
      code = r.code;
      size = n;
    }
  }
  for (let i = 0; i < 2; i++) {
    const r = renameForBrotli(code, options, true);
    if (brotli(r.code) >= size) break;
    code = r.code;
    size = brotli(code);
  }
  // A build rewrites class names and import paths, and adds the source banner.
  // Try the served script's binding map only if it buys at least two wire
  // bytes per extra pre-build byte. The picker also keeps the original seed
  // when it still beats the adjusted output.
  if (publicDir) {
    const wire = await Bun.file(join(publicDir, entry.rel)).text();
    assertMatchingBindings(code, wire, options);
    const r = renameForBrotli(wire, options, true);
    const adjusted = applyRenames(code, r.map, options);
    const cost = brotli(adjusted) - size;
    if (
      r.after < r.before &&
      r.before - r.after > 2 * cost &&
      size + cost < original.size
    ) {
      code = adjusted;
    }
  }
  return { winner, code, replacesInvalidSeed: !accepts(baseline.data) };
}
// A projection is only a scoring hint. Emit the original Rust candidate
// with the winning allocation, never the banner or any site replacements.
async function optimizeWire() {
  if (!site || !publicDir)
    throw new Error("wire search requires SITE and a shave build");
  const prior = candidate(entry.pick?.variant ?? 0, 0, entry.pick);
  const served = await Bun.file(join(publicDir, entry.rel)).text();
  const reference = await Bun.file(
    join(site, ".build/public", entry.rel),
  ).text();
  const goal = brotli(reference);
  assertMatchingBindings(prior.data.code, served, options);
  let best = brotli(served),
    winner = prior,
    code = prior.data.code;
  const result = () => ({ winner, code, replacesInvalidSeed: false });
  if (best < goal) return result();
  const banner = served.slice(0, served.indexOf("\n") + 1);
  const split = /["'`\n]/;
  const a = code.split(split),
    b = served.slice(banner.length).split(split);
  if (a.length !== b.length)
    throw new Error("unexpected site literal boundaries");
  const edits = new Map<string, string>();
  for (const [i, text] of a.entries())
    if (b[i] !== text) edits.set(text, b[i]!);
  const project = (text: string) =>
    banner + text.replace(/[^"'`\n]+/g, (t) => edits.get(t) ?? t);
  if (project(code) !== served)
    throw new Error("could not reproduce site edits");
  type Trial = ReturnType<typeof candidate>;
  const test = (c: Trial, raw: string, width: true | "alphabet") => {
    const projected = project(raw);
    assertMatchingBindings(raw, projected, options);
    const r = renameForBrotli(projected, options, width);
    const adjusted = applyRenames(raw, r.map, options);
    if (project(adjusted) !== r.code || !preservesTokens(adjusted)) return;
    const n = brotli(r.code);
    if (n < best) {
      winner = c;
      code = adjusted;
      best = n;
    }
  };
  test(prior, prior.data.code, true);
  if (best >= goal) test(prior, prior.data.code, "alphabet");
  // When there are few bindings, restart the greedy search from a permutation.
  if (best >= goal && code.length < 5000)
    for (let i = 1; i < STARTS && best >= goal; i++)
      test(prior, shuffleNames(prior.data.code, i, options), true);
  const seen = new Set<string>();
  for (let seed = 0; seed < STARTS && best >= goal; seed++) {
    const trials = [];
    for (let variant = 0; variant < 32; variant++) {
      const c = candidate(variant, seed, { compact_expressions: true });
      if (seen.has(c.data.code) || !accepts(c.data)) continue;
      seen.add(c.data.code);
      trials.push({ c, size: brotli(project(c.data.code)) });
    }
    trials.sort((a, b) => a.size - b.size);
    for (const { c } of trials.slice(0, 3)) {
      test(c, c.data.code, true);
      if (best < goal) break;
      // Spend the larger alphabet budget only on close contenders.
      if (winner === c && best - goal < 36) test(c, code, "alphabet");
      if (best < goal) break;
    }
  }
  console.error(`${entry.rel}: projected ${best - goal} B vs site`);
  return result();
}

const { winner, code, replacesInvalidSeed } = refine
  ? await optimizeWire()
  : await train();
if (!preservesTokens(code))
  throw new Error("JS rename changed reserved CSS tokens");
const edits = renamedBindings(winner.data.code, code, options);
const names = winner.data.names.map(([name, offsets]) => {
  for (const offset of offsets) {
    const replacement = edits.get(offset);
    if (replacement) {
      edits.delete(offset);
      return replacement;
    }
  }
  return name;
});
if (edits.size) throw new Error("native printer missed a renamed binding");
const pick = {
  ...winner.plan,
  variant: winner.variant,
  allocation: { source_hash: winner.data.source_hash, names },
};
console.log(JSON.stringify({ pick, code, replacesInvalidSeed }));
