// Cache raw Zstandard frames. The site owns the RFC 9842 envelope and tag.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import {
  constants as c,
  zstdCompressSync,
  zstdDecompressSync,
} from "node:zlib";
export type Delta = { bytes: Uint8Array; dictionary: Uint8Array };
const digest = (b: Uint8Array) => createHash("sha256").update(b).digest("hex");
export const deltaPath = (dir: string, { bytes, dictionary }: Delta) =>
  join(dir, digest(dictionary) + "." + digest(bytes) + ".zst");
export function verifyDelta({ bytes, dictionary }: Delta, frame: Buffer) {
  const decoded = zstdDecompressSync(frame, {
    dictionary,
    maxOutputLength: Math.max(1, bytes.length),
  });
  if (!decoded.equals(bytes))
    throw new Error("delta decoded to different bytes");
  return frame;
}
export function cachedDelta(dir: string, job: Delta) {
  let frame: Buffer;
  try {
    frame = readFileSync(deltaPath(dir, job));
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === "ENOENT") return;
    throw e;
  }
  return verifyDelta(job, frame);
}
// Compare independently trained frames only after checking every decoder
// result, including candidates that cannot win. Keep the first on ties.
export function combineDeltas(job: Delta, initial: Buffer, dirs: string[]) {
  let best = verifyDelta(job, initial);
  for (const dir of dirs) {
    const candidate = cachedDelta(dir, job);
    if (!candidate) throw new Error("missing frame " + deltaPath(dir, job));
    if (candidate.length < best.length) best = candidate;
  }
  return best;
}

export function trainDelta(
  job: Delta,
  initial: Buffer,
  level: number,
  target = 0,
) {
  let best = verifyDelta(job, initial);
  // The response length is already known at the build boundary. A streaming
  // decoder doesn't require the optional size field. Keep a standard frame.
  const trial = (
    params: Record<number, number>,
    dictionary = job.dictionary,
  ) => {
    const out = zstdCompressSync(job.bytes, {
      dictionary,
      params: {
        [c.ZSTD_c_compressionLevel]: level,
        [c.ZSTD_c_contentSizeFlag]: 0,
        ...params,
      },
    });
    if (out.length < best.length) best = out;
  };
  trial({});
  if (best.length > 32) {
    for (const n of [3, 9, 15, 16, 17, 18, 20, 22])
      trial({ [c.ZSTD_c_compressionLevel]: n });
    for (const n of [3, 4, 5])
      for (const strategy of [7, 8, 9])
        trial({
          [c.ZSTD_c_strategy]: strategy,
          [c.ZSTD_c_minMatch]: n,
          [c.ZSTD_c_targetLength]: 1024,
        });
  }
  // A few bytes often separate alternate parses. Only spend more offline
  // time when a different match cutoff can plausibly cross the target.
  if (
    target > 0 &&
    best.length >= target &&
    best.length - target <= 12 &&
    best.length > 40
  ) {
    search: for (const n of [3, 4, 5, 6])
      for (const strategy of [9, 8, 7, 6])
        for (const length of [16, 48, 128, 512, 4096, 8, 64, 192, 384]) {
          const options = {
            [c.ZSTD_c_strategy]: strategy,
            [c.ZSTD_c_minMatch]: n,
            [c.ZSTD_c_targetLength]: length,
          };
          trial(options);
          // Smaller match tables can avoid a costly short match on a tie.
          if (
            best.length >= target &&
            best.length - target <= 2 &&
            strategy === 9
          )
            trial({ ...options, [c.ZSTD_c_hashLog]: 11 });
          if (best.length < target) break search;
        }
  }
  // A raw history match counts backwards from the end. Skipping a few
  // leading bytes changes the encoder's hash table, but every distance
  // still refers to the same bytes in the original history. The final
  // verification always decodes with the complete advertised dictionary.
  if (target > 0 && best.length === target && job.dictionary.length > 16) {
    const formatted = (d: Uint8Array) =>
      new DataView(d.buffer, d.byteOffset, 4).getUint32(0, true) === 0xec30a437;
    if (!formatted(job.dictionary)) {
      for (let skip = 1; skip <= 8 && best.length === target; skip++) {
        const suffix = job.dictionary.subarray(skip);
        if (!formatted(suffix))
          trial(
            {
              [c.ZSTD_c_strategy]: 9,
              [c.ZSTD_c_minMatch]: 3,
              [c.ZSTD_c_targetLength]: 8,
            },
            suffix,
          );
      }
    }
  }
  return verifyDelta(job, best);
}
