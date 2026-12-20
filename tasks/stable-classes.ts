// Treat the previous release's class allocation as a preference. The current
// census always owns eligibility, including dynamic prefixes and suffixes.
import { nameIsFree, type ClassCensus } from "../src/classes.ts";

export function stableClasses(
  census: ClassCensus,
  current: ReadonlyMap<string, string>,
  previous: ReadonlyMap<string, string>,
  reserved: ReadonlySet<string>,
) {
  const used = new Set<string>();
  const result = new Map<string, string>();
  for (const allocation of [previous, current]) {
    for (const [from, to] of allocation) {
      if (
        census.renameable.has(from) &&
        !reserved.has(from) &&
        !result.has(from) &&
        !used.has(to) &&
        /^[a-z][a-z0-9]*$/.test(to) &&
        to.length < from.length &&
        nameIsFree(census, to)
      ) {
        used.add(to);
        result.set(from, to);
      }
    }
  }
  return result;
}
