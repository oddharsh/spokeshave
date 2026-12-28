import { expect, test } from "bun:test";
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { brotliCompressSync, zstdCompressSync } from "node:zlib";
import { transport } from "../src/transport.ts";
import { packFrames } from "../tasks/pack.ts";
import { twinPath } from "../tasks/brotli-cache.ts";
import { deltaPath } from "../tasks/delta-cache.ts";

test("frame packs bind both inputs, reject damage and verify decoded bytes", () => {
  const dir = mkdtempSync(join(tmpdir(), "pack-"));
  try {
    const a = join(dir, "br"),
      b = join(dir, "zst");
    mkdirSync(a);
    mkdirSync(b);
    const bytes = Buffer.from("test target"),
      dictionary = Buffer.from("test history"),
      job = { bytes, dictionary };
    const br = brotliCompressSync(bytes),
      zst = zstdCompressSync(bytes, { dictionary });
    writeFileSync(twinPath(a, bytes), br);
    writeFileSync(deltaPath(b, job), zst);
    const pack = packFrames(a, b),
      frames = transport(pack);
    expect(frames.size).toBe(2);
    expect(frames.twin(bytes)).toEqual(br);
    expect(frames.twin(dictionary)).toBeUndefined();
    expect(frames.delta(job)).toEqual(zst);
    expect(frames.delta({ bytes, dictionary: bytes })).toBeUndefined();
    expect(frames.delta({ bytes: dictionary, dictionary })).toBeUndefined();
    expect(() => transport(pack.subarray(0, -1))).toThrow();
    writeFileSync(twinPath(a, bytes), brotliCompressSync(dictionary));
    writeFileSync(deltaPath(b, job), zstdCompressSync(dictionary));
    const wrong = transport(packFrames(a, b));
    expect(() => wrong.twin(bytes)).toThrow();
    expect(() => wrong.delta(job)).toThrow();
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

import { moveField } from "../src/transport.ts";
import { trainDelta } from "../tasks/delta-cache.ts";
import { zstdDecompressSync } from "node:zlib";
test("a reconstructed family dictionary can immediately decode a page", () => {
  const old = Buffer.from("header body <main>article</main>".repeat(500));
  const current = Buffer.concat([old, Buffer.from("<footer>today</footer>")]);
  const page = Buffer.concat([current.subarray(-1100), Buffer.from("end")]);
  const frame = (bytes: Buffer, dictionary: Buffer) =>
    trainDelta(
      { bytes, dictionary },
      zstdCompressSync(bytes, { dictionary }),
      19,
    );
  const update = frame(current, old);
  const reconstructed = zstdDecompressSync(update, { dictionary: old });
  expect(reconstructed).toEqual(current);
  expect(
    zstdDecompressSync(frame(page, current), { dictionary: reconstructed }),
  ).toEqual(page);
});
test("a field move preserves keys, array order and the index order", () => {
  const row = '{"a":1,"__proto__":[2,3]}';
  const source = '{"two":' + row + ',"one":' + row + "}";
  const moved = moveField(source, { from: 1, to: 0, collection: true });
  expect(JSON.parse(moved)).toEqual(JSON.parse(source));
  expect(Object.keys(JSON.parse(moved))).toEqual(["two", "one"]);
  expect(moved).toStartWith('{"two":{"__proto__":');
  expect(() =>
    moveField('{"a":1,"a":2}', { from: 0, to: 1, collection: false }),
  ).toThrow();
});
