import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { brotliDecompressSync } from "node:zlib";
import { createHash } from "node:crypto";
export function dictionaries(root: string, dirs: string[]) {
  const digest = (b: Uint8Array) =>
    createHash("sha256").update(b).digest("hex");
  const dicts = new Map<string, Buffer>();
  for (const dir of dirs) {
    const path = join(root, dir);
    for (const file of readdirSync(path)) {
      const bytes = readFileSync(join(path, file));
      const dict = file.endsWith(".br") ? brotliDecompressSync(bytes) : bytes;
      dicts.set(digest(dict), dict);
    }
  }
  return dicts;
}
