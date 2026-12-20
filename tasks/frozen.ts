// Preserve the exact byte layout chosen by a previous, verified transform.
// The caller supplies every non-source input including transform versions.
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

function hash(text: string) {
  return createHash("sha256").update(text).digest("hex");
}
export function frozenOutput(dir: string, context: string, source: string) {
  const file = join(dir, hash(context) + hash(source));
  return {
    read(): string | undefined {
      let data: string;
      try {
        data = readFileSync(file, "utf8");
      } catch (e) {
        if ((e as NodeJS.ErrnoException).code === "ENOENT") return;
        throw e;
      }
      const output = data.slice(64);
      if (data.slice(0, 64) !== hash(output))
        throw new Error("corrupt transform output " + file);
      return output;
    },
    store(output: string) {
      writeFileSync(file, hash(output) + output, { flag: "wx" });
      return output;
    },
  };
}
