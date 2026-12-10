// JSON: exact. The output must parse to a value deep-equal to the source's.
// The site stages JSON as-is, so the reference is the staged bytes.
import { isDeepStrictEqual } from "node:util";
import type { OracleModule } from "./types.ts";

export default {
  reference: (source) => source,
  check: (source, output) => {
    let parsed: unknown;
    try {
      parsed = JSON.parse(output);
    } catch (error) {
      return {
        ok: false,
        reason: `output does not parse: ${String(error).slice(0, 120)}`,
      };
    }
    return isDeepStrictEqual(parsed, JSON.parse(source))
      ? { ok: true }
      : { ok: false, reason: "value differs" };
  },
} satisfies OracleModule;
