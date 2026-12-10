// The contract every per-kind oracle module meets. tasks/oracle.ts loads one
// module per kind from this folder: oracle/<kind>.ts.
export type Entry = {
  rel: string;
  kind: string;
  module?: boolean;
  source: string;
};

export type Verdict = { ok: true } | { ok: false; reason: string };

export type OracleModule = {
  // What the site ships for this input today, so bytes compare against it.
  reference: (source: string, entry: Entry) => Promise<string> | string;
  // Does `output` mean the same as `source`? Must not trust the shave crates.
  check: (
    source: string,
    output: string,
    entry: Entry,
  ) => Promise<Verdict> | Verdict;
};
