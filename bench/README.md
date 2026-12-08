# bench

The parser benchmark behind "Parsers" in [../docs/measurements.md](../docs/measurements.md):
ten JS parsers timed on the code spokeshave parses on aadhar.sh, plus the checks
that let classes.ts move from terser to yuku. It's a separate package so its
eleven parsers stay out of spokeshave's own install.

## Run it

```sh
bun install              # here and at the repo root (adapter.ts and share.ts load ../src)
bun corpus.ts ../../site # a checkout of oddharsh/site after `bun run build`; writes corpus.json
./matrix.sh              # about 10 minutes for the whole matrix; results.jsonl
bun report.ts            # report.md, one table per corpus
```

`matrix.sh` runs every cell in a fresh process, the whole matrix twice and
interleaved. Narrow it with `PARSERS`, `CORPORA`, `MODES` and `RUNTIMES`, for
example `PARSERS="terser yuku" MODES=scope ./matrix.sh`. One cell on its own is
`bun bench.ts yuku census scope` (or `node bench.ts ...`), and `ROUNDS` sets the
timed rounds (default 8 for census, 20 otherwise).

| File         | What it answers                                                                                                                                                         |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `corpus.ts`  | Builds the three corpora: `twins` (the readable scripts), `minified` (what rename.ts parses) and `census` (what classes.ts parses).                                     |
| `bench.ts`   | One parser, corpus and mode: `parse`, `walk` (parse, then one shared walker over the tree) or `scope` (parse plus scope analysis, for the three parsers that offer it). |
| `agree.ts`   | Do yuku and terser group identifier offsets into the same bindings?                                                                                                     |
| `adapter.ts` | Does `src/yuku-ast.ts` give every def the flags and counts terser does? Run it after a yuku bump.                                                                       |
| `share.ts`   | What share of rename.ts's time is parsing, and how long does one census take?                                                                                           |

## Pins

The release-age gate (`bunfig.toml`, one day) holds back three parsers from the
versions measured on 2026-12-08: yuku is at 0.30.0 (0.30.1 measured), @swc-next/parser
at 0.10.0 (0.10.1) and meriyah at 7.4.4 (7.4.5). Bump them once they clear the gate.

oxc's raw transfer runs only on Node: `rawTransferSupported()` is false on Bun,
so `matrix.sh` skips that cell there.
