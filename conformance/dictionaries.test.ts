import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { brotliCompressSync } from "node:zlib";
import { dictionaries } from "../tasks/dictionaries.ts";

test("rank and replay use the full decoded dictionary digest", () => {
  const root = mkdtempSync(join(tmpdir(), "shave-history-"));
  try {
    const page = Buffer.from("<title>example</title>");
    const script = Buffer.from("example()");
    mkdirSync(join(root, "previous"));
    writeFileSync(
      join(root, "previous", "page.dict.br"),
      brotliCompressSync(page),
    );
    writeFileSync(join(root, "module.js"), script);
    const loaded = dictionaries(root, ["."]);
    expect(loaded.size).toBe(2);
    for (const bytes of [page, script])
      expect(loaded.get(Bun.SHA256.hash(bytes, "hex"))).toEqual(bytes);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
