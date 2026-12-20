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
export function trainDelta(job: Delta, initial: Buffer, level: number) {
  let best = verifyDelta(job, initial);
  // The response length is already known at the build boundary. A streaming
  // decoder doesn't require the optional size field. Keep a standard frame.
  const trial = (params: Record<number, number>) => {
    const out = zstdCompressSync(job.bytes, {
      dictionary: job.dictionary,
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
  return verifyDelta(job, best);
}
