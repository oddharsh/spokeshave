// Call at the compression boundary, after the site's last byte rewrite.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { brotliDecompressSync } from "node:zlib";

export function twinPath(cache: string, bytes: Buffer) {
  return join(cache, createHash("sha256").update(bytes).digest("hex") + ".br");
}

export function verifyTwin(bytes: Buffer, stream: Buffer, label: string) {
  if (
    !brotliDecompressSync(stream, {
      maxOutputLength: Math.max(1, bytes.length),
    }).equals(bytes)
  )
    throw new Error("wrong twin " + label);
  return stream;
}

// On a miss the caller runs the normal site encoder. Corruption is a build error.
export function cachedTwin(cache: string, bytes: Buffer): Buffer | undefined {
  const path = twinPath(cache, bytes);
  let stream: Buffer;
  try {
    stream = readFileSync(path);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return;
    throw error;
  }
  return verifyTwin(bytes, stream, path);
}
