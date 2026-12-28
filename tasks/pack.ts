import { createHash } from "node:crypto";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { magic, transport } from "../src/transport.ts";

export function packFrames(br: string, zstd: string) {
  const parts = [magic];
  for (const [dir, pattern] of [
    [br, /^[a-f0-9]{64}\.br$/],
    [zstd, /^[a-f0-9]{64}\.[a-f0-9]{64}\.zst$/],
  ] as const) {
    for (const file of readdirSync(dir).sort()) {
      if (!pattern.test(file)) throw new Error("unexpected frame " + file);
      const key = Buffer.from(
        file.slice(0, file.lastIndexOf(".")).replace(".", ""),
        "hex",
      );
      const frame = readFileSync(join(dir, file));
      const header = Buffer.alloc(5);
      header.writeUInt8(key.length);
      header.writeUInt32BE(frame.length, 1);
      parts.push(header, key, frame);
    }
  }
  const body = Buffer.concat(parts);
  return Buffer.concat([body, createHash("sha256").update(body).digest()]);
}
if (import.meta.main) {
  const [br, zstd, out] = process.argv.slice(2);
  if (!br || !zstd || !out)
    throw new Error("usage: bun tasks/pack.ts br-dir delta-dir output");
  const data = packFrames(br, zstd);
  const { size, version } = transport(data);
  console.log({ size, version, bytes: data.length });
  writeFileSync(out, data);
}
