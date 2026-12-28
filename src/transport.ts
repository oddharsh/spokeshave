import { createHash } from "node:crypto";
import { brotliDecompressSync, zstdDecompressSync } from "node:zlib";
const digest = (bytes: Uint8Array) =>
  createHash("sha256").update(bytes).digest("hex");
export function verifyTwin(bytes: Buffer, stream: Buffer, label: string) {
  if (
    !brotliDecompressSync(stream, {
      maxOutputLength: Math.max(1, bytes.length),
    }).equals(bytes)
  )
    throw new Error("wrong twin " + label);
  return stream;
}

export type Delta = { bytes: Uint8Array; dictionary: Uint8Array };
export function verifyDelta({ bytes, dictionary }: Delta, frame: Buffer) {
  const decoded = zstdDecompressSync(frame, {
    dictionary,
    maxOutputLength: Math.max(1, bytes.length),
  });
  if (!decoded.equals(bytes))
    throw new Error("delta decoded to different bytes");
  return frame;
}
// Each record has a one-byte key length, a big-endian frame length,
// then SHA-256(target) or SHA-256(dictionary) || SHA-256(target), and the frame.
// The trailing digest detects damaged keys as well as truncated records.
export const magic = Buffer.from("SHAVE01\n");
export function transport(pack: Buffer) {
  const body = pack.subarray(0, -32);
  const version = digest(body);
  if (
    !body.subarray(0, magic.length).equals(magic) ||
    version !== pack.subarray(-32).toString("hex")
  )
    throw new Error("invalid Shave pack");
  const records = new Map<string, Buffer>();
  for (let pos = magic.length; pos < body.length;) {
    const n = body.readUInt8(pos),
      length = body.readUInt32BE(pos + 1);
    pos += 5;
    if ((n !== 32 && n !== 64) || !length || pos + n + length > body.length)
      throw new Error("invalid Shave record");
    const key = body.toString("hex", pos, pos + n);
    if (records.has(key)) throw new Error("duplicate Shave record");
    pos += n;
    records.set(key, body.subarray(pos, pos + length));
    pos += length;
  }
  return {
    version,
    size: records.size,
    twin(bytes: Buffer) {
      const key = digest(bytes);
      const frame = records.get(key);
      return frame && verifyTwin(bytes, frame, key);
    },
    delta(job: Delta) {
      const frame = records.get(digest(job.dictionary) + digest(job.bytes));
      return frame && verifyDelta(job, frame);
    },
  };
}

// Only for records whose consumers explicitly allow arbitrary key order.
// Never change the order of entries in a collection or of elements in arrays.
export type Move = { from: number; to: number; collection: boolean };
export function moveField(source: string, { from, to, collection }: Move) {
  const data: unknown = JSON.parse(source);
  if (JSON.stringify(data) !== source)
    throw new Error("requires canonical JSON");
  function entries(value: unknown) {
    if (!value || typeof value !== "object" || Array.isArray(value))
      throw new Error("expected a JSON record");
    return Object.entries(value);
  }
  function move(value: unknown) {
    const fields = entries(value);
    if (from < fields.length) fields.splice(to, 0, ...fields.splice(from, 1));
    return Object.fromEntries(fields);
  }
  return JSON.stringify(
    collection
      ? Object.fromEntries(entries(data).map(([k, v]) => [k, move(v)]))
      : move(data),
  );
}
