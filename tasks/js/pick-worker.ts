// pick.ts runs its renames here, one Worker per core.
import { renameForBrotli, shuffleNames } from "../../src/rename.ts";
import { brotli, meanSize, STARTS } from "./permute.ts";
import type { Job } from "./pick.ts";

declare const self: Worker;
self.onmessage = (event: MessageEvent<Job>) => {
  const job = event.data;
  const options = {
    module: job.module,
    toplevel: job.module,
    pinAfter: ["--"],
  };
  const renamed = (seed: number) =>
    renameForBrotli(shuffleNames(job.code, seed, options), options).code;
  // The same starts and sizes climb.ts measures.
  self.postMessage(
    job.kind === "score"
      ? brotli(renamed(job.seed))
      : Array.from({ length: STARTS }, (_, seed) => meanSize(renamed(seed))),
  );
};
