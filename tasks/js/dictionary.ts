// Offline only. An old dictionary votes for short identifiers by local
// context. Only the native compiler's binding assignments leave this search.
import { basename, join } from "node:path";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { constants as c, zstdCompressSync } from "node:zlib";
import { trainDelta } from "../delta-cache.ts";
import { refinedPrices } from "./prices.ts";
import { refineNames } from "./match.ts";
import { brotli } from "./permute.ts";
import type { Entry } from "../oracle/types.ts";

type PickPlan = {
  variant?: number;
  template_strings?: boolean;
  functions_first?: boolean;
  literal_first?: boolean;
  compact_expressions?: boolean;
  allocation?: { source_hash: number; names: string[] };
};
type Trace = { code: string; names: [string, number[]][]; source_hash: number };
const [manifest, root, output] = process.argv.slice(2),
  site = process.env.SITE;
if (!manifest || !root || !output || !site)
  throw Error(
    "SITE=... bun tasks/js/dictionary.ts manifest native-public output",
  );
const { DCZ_ZSTD_LEVEL, DCZ_HEADER_BYTES, parseShellDelta } = await import(
  join(site, "src/worker/lib/dictionary-names.ts")
);
const rows: (Entry & { pick?: PickPlan })[] = JSON.parse(
  readFileSync(manifest, "utf8"),
);
const dir = join(site, "src/dict/a-dict"),
  files = readdirSync(dir).sort();
const driver = join(import.meta.dir, "../../target/release/examples/train_js");
const letters = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ$_";
const ids = /(?<![\w$])[a-zA-Z_$](?![\w$])/g;
const mask = (s: string) => s.replace(ids, "@");
const context = (s: string, i: number, n: number) =>
  s.slice(Math.max(0, i - n), i + n + 1);

// The same stem may identify a CSS and a JS target. Join on the full
// dictionary digest, including when the logical JS input is nested.
const targets = new Map<string, number>();
const ad = join(site, ".build/public/ad");
for (const f of readdirSync(ad)) {
  const id = parseShellDelta(f);
  if (id)
    targets.set(
      id.base + "." + id.tag,
      readFileSync(join(ad, f)).length - DCZ_HEADER_BYTES,
    );
}

function* layouts(pick: PickPlan, templates: boolean) {
  yield pick;
  for (const template_strings of templates ? [false, true] : [false]) {
    for (const variant of new Set([
      pick.variant ?? 0,
      0,
      1,
      2,
      3,
      4,
      5,
      16,
      17,
      18,
      19,
    ])) {
      for (const functions_first of variant & 1 ? [false] : [false, true]) {
        for (const literal_first of [false, true])
          for (const compact_expressions of [false, true])
            yield {
              variant,
              template_strings,
              functions_first,
              literal_first,
              compact_expressions,
            };
      }
    }
  }
}

for (const entry of rows) {
  if (entry.kind !== "js") continue;
  const dictionaries = files
    .filter(
      (f) => f.replace(/\.[a-f0-9]{8}\.js$/, ".js") === basename(entry.rel),
    )
    .map((f) => readFileSync(join(dir, f)))
    .map((dictionary) => ({
      dictionary,
      target: targets.get(
        basename(entry.rel, ".js") + "." + Bun.SHA256.hash(dictionary, "hex"),
      ),
    }))
    .filter((pair) => pair.target !== undefined);
  if (!dictionaries.length) continue;
  const source = readFileSync(entry.source, "utf8");
  function run(pick: PickPlan | undefined, constraints = false) {
    const result = Bun.spawnSync([driver], {
      stdin: Buffer.from(
        JSON.stringify({
          source,
          module: !!entry.module,
          pick: pick ?? {},
          constraints,
        }),
      ),
    });
    if (!result.success) throw Error(result.stderr.toString());
    return JSON.parse(result.stdout.toString());
  }
  const initial: Trace = run(entry.pick);
  const served = readFileSync(join(root, entry.rel), "utf8");
  const goal = brotli(
    readFileSync(join(site, ".build/public", entry.rel), "utf8"),
  );
  const banner = served.slice(0, served.indexOf("\n") + 1);
  const split = /["'`\n]/,
    raw = initial.code.split(split),
    wire = served.slice(banner.length).split(split);
  const edits = new Map<string, string>();
  for (const [i, v] of raw.entries()) if (v !== wire[i]) edits.set(v, wire[i]!);
  const project = (code: string) =>
    banner + code.replace(/[^"'`\n]+/g, (t) => edits.get(t) ?? t);
  if (project(initial.code) !== served)
    throw Error("cannot project " + entry.rel);
  const tokens = (s: string) =>
    [...new Set(s.match(/--[\w-]+/g))].sort().join(" ");
  function score(text: string, refine: boolean) {
    const bytes = Buffer.from(text);
    let wins = 0,
      total = 0;
    for (const { dictionary, target } of dictionaries) {
      const frame = zstdCompressSync(bytes, {
        dictionary,
        params: {
          [c.ZSTD_c_compressionLevel]: DCZ_ZSTD_LEVEL,
          [c.ZSTD_c_contentSizeFlag]: 0,
        },
      });
      const size = refine
        ? trainDelta({ bytes, dictionary }, frame, DCZ_ZSTD_LEVEL, target)
            .length
        : frame.length;
      if (size < target!) wins++;
      total += size;
    }
    return { wins, total };
  }
  const candidates: {
    wins: number;
    total: number;
    size: number;
    pick: PickPlan;
  }[] = [];
  const emitted = new Set<string>();
  const templates = dictionaries.some(({ dictionary }) =>
    dictionary.includes(96),
  );
  for (const plan of layouts(entry.pick ?? {}, templates)) {
    const prior: Trace = run(plan);
    if (emitted.has(prior.code) || tokens(prior.code) !== tokens(initial.code))
      continue;
    emitted.add(prior.code);
    const [live, blocked]: [number[][], string[]] = run(plan, true);
    const base = Buffer.from(prior.code).toString("latin1"),
      masked = mask(base);
    const radii = [32, 16, 8, 4];
    const positions = prior.names.map(([name, offsets]) =>
      name.length === 1 ? offsets : [],
    );
    const hints = dictionaries
      .map(({ dictionary: dict }) => {
        const text = dict.toString("latin1"),
          keys = mask(text);
        const votes = positions.map(() => new Map<string, number>());
        let hits = 0;
        for (const n of radii) {
          const index = new Map<string, string>();
          for (const match of text.matchAll(ids)) {
            const key = context(keys, match.index, n);
            index.set(
              key,
              index.has(key) && index.get(key) !== match[0] ? "" : match[0],
            );
          }
          positions.forEach((offsets, i) => {
            for (const off of offsets) {
              const val = index.get(context(masked, off, n));
              if (!val || blocked.includes(val)) continue;
              hits += n;
              const v = votes[i]!;
              v.set(val, (v.get(val) ?? 0) + n);
            }
          });
        }
        return { hits, votes };
      })
      .sort((a, b) => b.hits - a.hits);
    const seen = new Set<string>();
    for (const hint of hints.slice(0, 3)) {
      const prefs = hint.votes.map((v) => [...v].sort((a, b) => b[1] - a[1]));
      const order = positions
        .map((_, i) => i)
        .sort((a, b) => (prefs[b]![0]?.[1] ?? 0) - (prefs[a]![0]?.[1] ?? 0));
      attempt: for (const strength of [0, 80, 300, Infinity]) {
        const names = prior.names.map(([name]) => name);
        const used = new Map<string, Set<number>>();
        for (const i of order) {
          const old = names[i]!;
          if (old.length !== 1) continue;
          const options = [
            ...prefs[i]!.filter(([, value]) => value > strength).map(
              ([v]) => v,
            ),
            old,
            ...letters,
          ];
          const chosen = options.find(
            (name) =>
              !blocked.includes(name) &&
              live[i]!.every((s) => !used.get(name)?.has(s)),
          );
          if (!chosen) continue attempt;
          names[i] = chosen;
          if (!used.has(chosen)) used.set(chosen, new Set());
          for (const s of live[i]!) used.get(chosen)!.add(s);
        }
        const key = JSON.stringify(names);
        if (seen.has(key)) continue;
        seen.add(key);
        const pick = {
          ...plan,
          allocation: { source_hash: prior.source_hash, names },
        };
        const next: Trace = run(pick);
        if (tokens(next.code) !== tokens(prior.code)) continue;
        const text = project(next.code);
        candidates.push({ ...score(text, false), size: brotli(text), pick });
      }
    }
  }
  // Context votes can favor one generation of a script over all others.
  // Search the original and strongest predicted layout against actual frames.
  // The strongest win anchors the search while a missed dictionary varies.
  function refine(plan: PickPlan) {
    const trace: Trace = run(plan);
    const wire = project(trace.code);
    const margins = dictionaries.map(
      ({ dictionary, target }) =>
        zstdCompressSync(wire, {
          dictionary,
          params: {
            [c.ZSTD_c_compressionLevel]: DCZ_ZSTD_LEVEL,
            [c.ZSTD_c_contentSizeFlag]: 0,
          },
        }).length - target!,
    );
    const missed = margins
      .map((margin, i) => ({ margin, i }))
      .filter((x) => x.margin >= 0)
      .sort((a, b) => a.margin - b.margin);
    if (!missed.length) return;
    const anchor = margins.indexOf(Math.min(...margins));
    const [live, blocked]: [number[][], string[]] = run(plan, true);
    for (const index of new Set([
      0,
      Math.floor(missed.length / 2),
      missed.length - 1,
    ])) {
      const focus = missed[index]!.i;
      const sample = new Set([focus, anchor]);
      const alphabet =
        dictionaries[focus]!.dictionary.toString().match(ids) ?? [];
      const loss = (code: string) => {
        const text = project(code);
        let cost = 0;
        for (const i of sample) {
          const { dictionary, target } = dictionaries[i]!;
          const gap =
            zstdCompressSync(text, {
              dictionary,
              params: {
                [c.ZSTD_c_compressionLevel]: 16,
                [c.ZSTD_c_contentSizeFlag]: 0,
              },
            }).length - target!;
          // Once ahead, prefer fixing a miss over adding more headroom.
          cost += Math.max(-6, gap) + Math.min(0, gap) * 0.04;
        }
        return cost;
      };
      for (const names of refineNames(
        trace.code,
        trace.names,
        live,
        blocked,
        alphabet,
        loss,
      )) {
        const pick = {
          ...plan,
          allocation: { source_hash: trace.source_hash, names },
        };
        const next: Trace = run(pick);
        if (tokens(next.code) !== tokens(initial.code)) continue;
        const text = project(next.code);
        candidates.push({ ...score(text, false), size: brotli(text), pick });
      }
    }
  }
  const strongest = candidates.reduce<(typeof candidates)[number] | undefined>(
    (top, v) =>
      !top || v.wins > top.wins || (v.wins === top.wins && v.size < top.size)
        ? v
        : top,
    undefined,
  );
  refine(entry.pick ?? {});
  if (strongest) refine(strongest.pick);
  // Shortlist by predicted wins first, then check actual frames on both
  // sides. A final whole-site rebuild still owns the importer URLs.
  candidates.sort(
    (a, b) => b.wins - a.wins || a.size - b.size || a.total - b.total,
  );
  const before = score(served, true);
  // For a strong delta candidate a few bytes over the cold budget, try
  // changing the least used symbols first. Offsets are UTF-8 byte positions.
  // Only the native replay of the resulting allocation is scored for use.
  function price(text: string, cost: string, mode = "--standard") {
    const result = Bun.spawnSync(
      [
        join(import.meta.dir, "../../target/release/examples/shave-price"),
        mode,
        cost,
      ],
      { stdin: Buffer.from(text) },
    );
    if (!result.success || !result.stdout.length)
      throw Error("build the price encoder with bun tasks/price.ts");
    return result.stdout.length;
  }
  function fitsRefined(text: string) {
    return refinedPrices.some((cost) => price(text, cost, "--refine") < goal);
  }
  function polish(pick: PickPlan, trace: Trace, cost: string, size: number) {
    const [live, blocked]: [number[][], string[]] = run(pick, true);
    const names = pick.allocation!.names;
    const bytes = Buffer.from(trace.code);
    const order = trace.names
      .map(([, offsets], i) => ({ offsets, i }))
      .filter(({ offsets, i }) => offsets.length && names[i]!.length === 1)
      .sort((a, b) => a.offsets.length - b.offsets.length);
    let budget = 2600;
    for (let pass = 0; pass < 3; pass++) {
      const start = size;
      for (const { offsets, i } of order) {
        for (const v of "etnrislaocudpmfhgbwvyxk") {
          if (
            v === names[i] ||
            blocked.includes(v) ||
            names.some(
              (x, j) =>
                x === v && live[i]!.some((scope) => live[j]!.includes(scope)),
            )
          )
            continue;
          for (const offset of offsets) bytes[offset] = v.charCodeAt(0);
          const trial = price(project(bytes.toString()), cost);
          if (trial < size) {
            size = trial;
            names[i] = v;
            if (size < goal) return;
            break;
          }
          for (const offset of offsets) bytes[offset] = names[i]!.charCodeAt(0);
          if (--budget <= 0) return;
        }
      }
      if (size === start) break;
    }
  }
  let best = before;
  let polished = false;
  for (const candidate of candidates.slice(0, 12)) {
    const trace: Trace = run(candidate.pick);
    let text = project(trace.code);
    if (candidate.size >= goal) {
      const costs = ["0.8", "0.9", "0.95", "1", "1.01", "1.05", "1.1", "1.15"];
      const { cost, size } = costs
        .map((cost) => ({ cost, size: price(text, cost) }))
        .sort((a, b) => a.size - b.size)[0]!;
      if (size >= goal && !fitsRefined(text)) {
        if (polished || size > goal + 36 || candidate.wins <= best.wins)
          continue;
        polished = true;
        polish(candidate.pick, trace, cost, size);
        const verified: Trace = run(candidate.pick);
        if (tokens(verified.code) !== tokens(initial.code)) continue;
        text = project(verified.code);
        if (price(text, cost) >= goal && !fitsRefined(text)) continue;
      }
    }
    const actual = score(text, true);
    if (
      actual.wins > best.wins ||
      (actual.wins === best.wins && actual.total < best.total)
    ) {
      best = actual;
      entry.pick = candidate.pick;
    }
  }
  console.log(entry.rel, best.wins - before.wins, before.total - best.total);
}
writeFileSync(output, JSON.stringify(rows));
