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
    // f-dict/previous holds the dictionary replaced on the last roll.
    for (const entry of readdirSync(path, {
      recursive: true,
      withFileTypes: true,
    })) {
      if (!entry.isFile()) continue;
      const file = entry.name;
      const bytes = readFileSync(join(entry.parentPath, file));
      const dict = file.endsWith(".br") ? brotliDecompressSync(bytes) : bytes;
      dicts.set(digest(dict), dict);
    }
  }
  return dicts;
}
