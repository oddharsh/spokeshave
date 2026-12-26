// Offline single-byte name search. Each candidate is a complete allocation.
// The native compiler independently rechecks it against the current scopes.
export function* refineNames(
  code: string,
  trace: [string, number[]][],
  live: number[][],
  blocked: string[],
  alphabet: Iterable<string>,
  score: (text: string) => number,
) {
  const bytes = Buffer.from(code);
  const names = trace.map(([name]) => name);
  const order = trace
    .map(([, offsets], i) => ({ i, count: offsets.length }))
    .filter(({ i, count }) => count && /^[a-zA-Z_$]$/.test(names[i]!))
    .sort((a, b) => b.count - a.count);
  const choices = [...new Set(alphabet)].filter(
    (name) => /^[a-zA-Z_$]$/.test(name) && !blocked.includes(name),
  );
  const overlaps = (i: number, j: number) =>
    live[i]!.some((scope) => live[j]!.includes(scope));
  const assign = (i: number, name: string) => {
    names[i] = name;
    for (const off of trace[i]![1]) bytes[off] = name.charCodeAt(0);
  };
  let best = score(code);
  for (let pass = 0; pass < 2; pass++) {
    const start = best;
    for (const { i } of order) {
      for (const next of choices) {
        const old = names[i]!;
        if (old === next) continue;
        // If the spelling is taken, a two-way swap may still be legal.
        let other = -1;
        for (let j = 0; j < names.length; j++) {
          if (names[j] !== next || !overlaps(i, j)) continue;
          if (other !== -1) {
            other = -2;
            break;
          }
          other = j;
        }
        if (other === -2) continue;
        if (
          other >= 0 &&
          names.some((v, j) => j !== i && v === old && overlaps(other, j))
        )
          continue;
        assign(i, next);
        if (other >= 0) assign(other, old);
        const cost = score(bytes.toString());
        if (cost < best) best = cost;
        else {
          assign(i, old);
          if (other >= 0) assign(other, next);
        }
      }
    }
    if (best === start) break;
    yield [...names];
  }
}
