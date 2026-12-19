// Runs the oracle on code that rejects promises nobody handles, and prints the
// verdicts as JSON with the number of rejection listeners left after them.
// core.test.ts runs it as its own process, because bun test fails a test on an
// unhandled rejection before any process listener sees it, and the symptom this
// guards is the exit code of the process.
import { compare } from "../../src/oracle.ts";
import type { Verdict } from "../../src/oracle.ts";

const script = (code: string) => ({ code, kind: "script" as const });
const typeError = script("(async () => { await 0; null.x; })();");
const rangeError = script(
  "(async () => { await 0; throw new RangeError(); })();",
);
const handled = script("Promise.reject(new TypeError()).catch(() => {});");

// With "host", the host process rejects a promise of its own while a run is
// live, which has to keep Bun's default: printed, and exit code 1.
if (process.argv[2] === "host") {
  const live = compare(typeError, typeError);
  void Promise.reject(new Error("the host's own rejection"));
  console.log(JSON.stringify([await live]));
  process.exit();
}

const verdicts: Verdict[] = [
  await compare(typeError, typeError),
  await compare(typeError, rangeError),
  await compare(typeError, script("(async () => { await 0; })();")),
  await compare(handled, handled),
  ...(await Promise.all([
    compare(typeError, rangeError),
    compare(rangeError, typeError),
  ])),
];
// Every run is over, so the oracle's listener has to be gone with them.
console.log(
  JSON.stringify({
    verdicts,
    listeners: process.listenerCount("unhandledRejection"),
  }),
);
