// Check the final site builds, including hash changes in importers.
import { basename, join } from "node:path";
import { brotliDecompressSync } from "node:zlib";
import type { Entry } from "../oracle/types.ts";

const [manifest, publicDir] = process.argv.slice(2);
const site = process.env.SITE;
if (!manifest || !publicDir || !site)
  throw new Error(
    "usage: SITE=... bun tasks/js/check-wire.ts picks.json public-dir",
  );

const entries: Entry[] = await Bun.file(manifest).json();
const scripts = entries.filter((e) => e.kind === "js");
if (!scripts.length) throw new Error("no JS in manifest");

async function sizes(root: string) {
  const assets = new Map<string, string>();
  for await (const path of new Bun.Glob("a/*.js.br").scan(root)) {
    const file = basename(path).replace(/\.[\da-f]{8}\.js\.br$/, ".js");
    if (assets.has(file)) throw new Error(`multiple assets for ${file}`);
    assets.set(file, path);
  }
  const result = new Map<string, number>();
  for (const { rel } of scripts) {
    if (rel.startsWith("/") || rel.split("/").includes(".."))
      throw new Error("invalid script path");
    const asset = assets.get(basename(rel));
    if (!asset) throw new Error(`missing asset for ${rel}`);
    assets.delete(basename(rel));
    const data = await Bun.file(join(root, asset)).bytes();
    if (
      !brotliDecompressSync(data).equals(
        await Bun.file(join(root, rel)).bytes(),
      )
    )
      throw new Error(`wrong Brotli twin for ${rel}`);
    result.set(rel, data.length);
  }
  if (assets.size) throw new Error("JS assets missing from manifest");
  return result;
}
const siteBytes = await sizes(join(site, ".build/public"));
const shaveBytes = await sizes(publicDir);
let saved = 0,
  wins = 0;
for (const [rel, before] of siteBytes) {
  const after = shaveBytes.get(rel)!;
  if (after < before) wins++;
  saved += before - after;
  console.log(`${rel}: ${before} -> ${after} B`);
}
console.log(`${wins}/${scripts.length} strictly smaller, ${saved} B saved`);
if (wins !== scripts.length) process.exitCode = 1;
