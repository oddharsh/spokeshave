// oracle.ts: check every file the `shave` driver wrote with its kind's oracle,
// and compare brotli q11 bytes against what the site ships today.
//
//   bun tasks/oracle.ts <manifest.json> <out-dir> [kind...]
//
// A missing output (the driver refused the file) counts as a failure.
import { existsSync, readFileSync } from "node:fs";
import { brotliCompressSync, constants as zlib } from "node:zlib";
import type { Entry, OracleModule, Verdict } from "./oracle/types.ts";

const [manifestPath, outDir, ...only] = process.argv.slice(2);
if (!manifestPath || !outDir)
  throw new Error("usage: oracle.ts <manifest.json> <out-dir> [kind...]");
const entries: Entry[] = JSON.parse(readFileSync(manifestPath, "utf8"));

const brotli = (text: string) =>
  brotliCompressSync(Buffer.from(text), {
    params: {
      [zlib.BROTLI_PARAM_QUALITY]: 11,
      [zlib.BROTLI_PARAM_SIZE_HINT]: Buffer.byteLength(text),
    },
  }).length;

type Row = {
  rel: string;
  kind: string;
  verdict: Verdict;
  ours: number;
  reference: number;
  raw_ours: number;
  raw_reference: number;
};
const rows: Row[] = [];
const modules = new Map<string, OracleModule>();
for (const entry of entries) {
  if (only.length && !only.includes(entry.kind)) continue;
  const oracle =
    modules.get(entry.kind) ??
    (await import(`./oracle/${entry.kind === "svg" ? "xml" : entry.kind}.ts`))
      .default;
  modules.set(entry.kind, oracle);
  const source = readFileSync(entry.source, "utf8");
  const reference = await oracle.reference(source, entry);
  const outPath = `${outDir}/${entry.rel}`;
  const output = existsSync(outPath) ? readFileSync(outPath, "utf8") : null;
  const verdict: Verdict =
    output === null
      ? { ok: false, reason: "no output (refused)" }
      : await oracle.check(source, output, entry);
  const ours = output === null ? brotli(reference) : brotli(output);
  rows.push({
    rel: entry.rel,
    kind: entry.kind,
    verdict,
    ours,
    reference: brotli(reference),
    raw_ours: output?.length ?? reference.length,
    raw_reference: reference.length,
  });
}

for (const row of rows)
  if (!row.verdict.ok)
    console.log(`FAIL ${row.kind} ${row.rel}: ${row.verdict.reason}`);
console.log(
  "\nkind   files  pass   brotli ours  brotli site   delta    raw ours   raw site",
);
for (const [kind, group] of Object.entries(
  Object.groupBy(rows, (r) => r.kind),
)) {
  const sum = (k: keyof Row) =>
    group!.reduce((s, r) => s + (r[k] as number), 0);
  const pass = group!.filter((r) => r.verdict.ok).length;
  const delta = sum("ours") - sum("reference");
  console.log(
    `${kind.padEnd(6)} ${String(group!.length).padStart(5)} ${String(pass).padStart(5)} ${String(sum("ours")).padStart(12)} ${String(sum("reference")).padStart(12)} ${String(delta).padStart(7)} ${String(sum("raw_ours")).padStart(10)} ${String(sum("raw_reference")).padStart(10)}`,
  );
}
