import { test, expect } from "bun:test";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { zstdCompressSync, zstdDecompressSync } from "node:zlib";
import {
  combineDeltas,
  cachedDelta,
  deltaPath,
  trainDelta,
} from "../tasks/delta-cache.ts";
import { frozenOutput } from "../tasks/frozen.ts";

test("a trained delta needs the exact dictionary and target", () => {
  const dir = mkdtempSync(join(tmpdir(), "shave-dcz-"));
  try {
    const dictionary = Buffer.from(
      Array.from({ length: 1000 }, (_, i) => "<p>note " + i + "</p>").join(""),
    );
    const bytes = Buffer.concat([dictionary, Buffer.from("!")]);
    const job = { dictionary, bytes };
    const baseline = zstdCompressSync(bytes, {
      dictionary,
      params: { 100: 19 },
    });
    const best = trainDelta(job, baseline, 19);
    expect(best.length).toBeLessThan(baseline.length);
    expect(zstdDecompressSync(best, { dictionary })).toEqual(bytes);
    const tied = trainDelta(job, best, 19, best.length);
    expect(tied.length).toBeLessThanOrEqual(best.length);
    expect(zstdDecompressSync(tied, { dictionary })).toEqual(bytes);
    const path = deltaPath(dir, job);
    writeFileSync(path, best);
    expect(cachedDelta(dir, job)).toEqual(best);
    expect(cachedDelta(dir, { bytes, dictionary: bytes })).toBeUndefined();
    expect(cachedDelta(dir, { bytes: dictionary, dictionary })).toBeUndefined();
    writeFileSync(path, zstdCompressSync(Buffer.from("other")));
    expect(() => cachedDelta(dir, job)).toThrow("different bytes");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
test("combining frames rejects missing or corrupt candidates even after a win", () => {
  const dirs = [0, 1].map(() => mkdtempSync(join(tmpdir(), "shave-combine-")));
  try {
    const dictionary = Buffer.from("known dictionary history ".repeat(100));
    const job = {
      dictionary,
      bytes: Buffer.concat([dictionary, Buffer.from("!")]),
    };
    const initial = zstdCompressSync(job.bytes);
    const small = zstdCompressSync(job.bytes, {
      dictionary,
      params: { 200: 0 },
    });
    expect(small.length).toBeLessThan(initial.length);
    const [a, b] = dirs.map((dir) => deltaPath(dir, job));
    writeFileSync(a!, small);
    expect(() => combineDeltas(job, initial, dirs)).toThrow("missing frame");
    writeFileSync(b!, initial);
    expect(combineDeltas(job, initial, dirs)).toEqual(small);
    expect(combineDeltas(job, initial, [...dirs].reverse())).toEqual(small);
    writeFileSync(
      b!,
      zstdCompressSync(Buffer.from("different bytes and not the expected job")),
    );
    expect(() => combineDeltas(job, initial, dirs)).toThrow("different bytes");
  } finally {
    for (const dir of dirs) rmSync(dir, { recursive: true, force: true });
  }
});
test("a frozen transform misses on input or configuration drift", () => {
  const dir = mkdtempSync(join(tmpdir(), "shave-frozen-"));
  try {
    const f = frozenOutput(dir, "v1", "code");
    expect(f.read()).toBeUndefined();
    f.store("min");
    expect(f.read()).toBe("min");
    expect(frozenOutput(dir, "v1", "code ").read()).toBeUndefined();
    expect(frozenOutput(dir, "v2", "code").read()).toBeUndefined();
    expect(() => f.store("other")).toThrow();
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
