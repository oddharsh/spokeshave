import { expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { brotliCompressSync } from "node:zlib";
import { cachedTwin, twinPath } from "../tasks/brotli-cache.ts";

test("cache hits require the exact final bytes, even after renaming", () => {
  const dir = mkdtempSync(join(tmpdir(), "shave-cache-"));
  try {
    const input = Buffer.from('<link href="/a/site.12345678.css">');
    const changed = Buffer.from('<link href="/a/site.87654321.css">');
    const path = twinPath(dir, input);
    const b = brotliCompressSync(input);
    writeFileSync(path, b);
    expect(cachedTwin(dir, input)).toEqual(b);
    expect(cachedTwin(dir, changed)).toBeUndefined();
    writeFileSync(path, brotliCompressSync(changed));
    expect(() => cachedTwin(dir, input)).toThrow("wrong twin");
    writeFileSync(path, b.subarray(0, 2));
    expect(() => cachedTwin(dir, input)).toThrow();
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
