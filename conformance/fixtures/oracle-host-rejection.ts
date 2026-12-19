// The host process rejects a promise of its own while an oracle run is live.
// With no listener of its own, that keeps Bun's default: the rejection is
// printed, the process exits 1 once this module ends, and the timer never
// fires. With "listener", the host handles it, so nothing is printed, the
// timer fires and the process exits 0.
import { compare } from "../../src/oracle.ts";

if (process.argv[2] === "listener") process.on("unhandledRejection", () => {});
const typeError = {
  code: "(async () => { await 0; null.x; })();",
  kind: "script" as const,
};
const live = compare(typeError, typeError);
void Promise.reject(new Error("the host's own rejection"));
await live;
setTimeout(() => console.log("the host's timer"), 0);
