// Offline only. An old dictionary votes for short identifiers by local
// context. Only the native compiler's binding assignments leave this search.
import { join } from "node:path";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { constants as c, zstdCompressSync } from "node:zlib";
import { brotli } from "./permute.ts";
import type { Entry } from "../oracle/types.ts";

type PickPlan = {
  variant?: number;
  allocation?: { source_hash: number; names: string[] };
};
type Trace = { code: string; names: [string, number[]][]; source_hash: number };
const [manifest, root, output] = process.argv.slice(2),
  site = process.env.SITE;
if (!manifest || !root || !output || !site)
  throw Error(
    "SITE=... bun tasks/js/dictionary.ts manifest native-public output",
  );
const { DCZ_ZSTD_LEVEL } = await import(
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

for (const entry of rows) {
  if (entry.kind !== "js") continue;
  const dictionaries = files
    .filter((f) => f.replace(/\.[a-f0-9]{8}\.js$/, ".js") === entry.rel)
    .map((f) => readFileSync(join(dir, f)));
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
  const prior: Trace = run(entry.pick);
  const [live, blocked]: [number[][], string[]] = run(entry.pick, true);
  const served = readFileSync(join(root, entry.rel), "utf8");
  const goal = brotli(
    readFileSync(join(site, ".build/public", entry.rel), "utf8"),
  );
  const banner = served.slice(0, served.indexOf("\n") + 1);
  const split = /["'`\n]/,
    raw = prior.code.split(split),
    wire = served.slice(banner.length).split(split);
  const edits = new Map<string, string>();
  for (const [i, v] of raw.entries()) if (v !== wire[i]) edits.set(v, wire[i]!);
  const project = (code: string) =>
    banner + code.replace(/[^"'`\n]+/g, (t) => edits.get(t) ?? t);
  if (project(prior.code) !== served)
    throw Error("cannot project " + entry.rel);
  const tokens = (s: string) =>
    [...new Set(s.match(/--[\w-]+/g))].sort().join(" ");
  const base = Buffer.from(prior.code).toString("latin1"),
    masked = mask(base);
  const radii = [32, 16, 8, 4];
  const positions = prior.names.map(([name, offsets]) =>
    name.length === 1 ? offsets : [],
  );
  const hints = dictionaries
    .map((dict) => {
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
  const score = (text: string) =>
    dictionaries.map(
      (dictionary) =>
        zstdCompressSync(text, {
          dictionary,
          params: {
            [c.ZSTD_c_compressionLevel]: DCZ_ZSTD_LEVEL,
            [c.ZSTD_c_contentSizeFlag]: 0,
          },
        }).length,
    );
  const original = score(served);
  let best = 0,
    saved = 0;
  const seen = new Set<string>();
  for (const hint of hints.slice(0, 6)) {
    const prefs = hint.votes.map((v) => [...v].sort((a, b) => b[1] - a[1]));
    const order = positions
      .map((_, i) => i)
      .sort((a, b) => (prefs[b]![0]?.[1] ?? 0) - (prefs[a]![0]?.[1] ?? 0));
    attempt: for (const strength of [0, 32, 80, 140, 200, 300, 450, 650, 900]) {
      const names = prior.names.map(([name]) => name);
      const used = new Map<string, Set<number>>();
      for (const i of order) {
        const old = names[i]!;
        if (old.length !== 1) continue;
        const options = [
          ...prefs[i]!.filter(([, value]) => value > strength).map(([v]) => v),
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
        ...entry.pick,
        allocation: { source_hash: prior.source_hash, names },
      };
      const next: Trace = run(pick);
      if (tokens(next.code) !== tokens(prior.code)) continue;
      const text = project(next.code);
      if (brotli(text) >= goal) continue;
      const sizes = score(text);
      const gain = original.reduce((v, x, i) => v + x - sizes[i]!, 0);
      const rank =
        gain +
        original.reduce((v, x, i) => v + Math.sign(x - sizes[i]!) * 10, 0);
      if (gain > 0 && rank > best) {
        best = rank;
        saved = gain;
        entry.pick = pick;
      }
    }
  }
  console.log(entry.rel, saved);
}
writeFileSync(output, JSON.stringify(rows));
