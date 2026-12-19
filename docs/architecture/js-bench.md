# JS benchmark, layer by layer

```sh
bun tasks/bench/run.ts ~/noodling/shave-corpus/corpus.json <out-dir>
```

That one command builds `tasks/bench` (its own cargo workspace, target dir
`tasks/bench/target`), times oxc and swc-next layer by layer in Rust and
terser layer by layer in Bun, times 6 whole pipelines for reference, checks
every output with the vm oracle, runs the controls, and prints the tables
below to `<out-dir>/tables.md`. `BENCH_ITERS` changes the 25 measured
iterations. A full run takes 92 s.

Measured 2026-12-07 on a Mac15,10 (Apple M3 Max: 14 cores, 10 performance
and 4 efficiency, 36 GiB), macOS 27.3, rustc 1.100.0, Bun 1.4.6-canary.1. The
input is the corpus's 27 JS twins, 649,805 B. Every run happened on one
thread, in process, after 5 warm-up runs per file.

## Method

- **Layers.** Each layer is wrapped in its own timer, and the layers run in the
  order the engine runs them, so a layer sees the AST its predecessor left.
  oxc follows `Minifier::build` at 0.161.0: parse, semantic, compress (with
  that scoping), a second semantic with nodes and the class table (the
  mangler's), mangle, codegen. swc-next fuses compress and mangle into one
  traversal, so `minify` is that fused layer. `compress-only` and
  `mangle-only` run on fresh parses to show the split, and `semantic` times
  the standalone analysis, which the minifier doesn't reuse (it builds its
  own). terser follows `lib/minify.js` at 5.51.2: parse, compress (2 passes),
  `figure_out_scope`, mangle (char frequency, names, private names), output.
- **Options.** oxc gets the site's `OXC_MINIFY_OPTIONS`, with `module` and
  `mangle.toplevel` true for the 3 declared modules, as `tools/build.ts` step 3
  does. terser, swc-next and @swc/wasm get spokeshave's engine options
  (`src/engines.ts`), with toplevel following the declared kind. 9 declared
  scripts carry `export`, so the parsers that need a source type parse them as
  modules, as spokeshave's `engineInput` does.
- **Numbers.** For each layer, iteration i summed over the 27 files gives one
  total; the tables show the median and p10..p90 of the 25 totals. MB/s is
  649,805 B over the median.
- **Pins.** oxc crates `=0.161.0` and npm oxc-minify 0.161.0 (the site's).
  swc-next is a git dependency pinned to `d6ede62a` in `tasks/bench/Cargo.toml`; its
  transitive crates resolve in the bench's own lockfile, not swc-next's.
  terser 5.51.2 and @swc/wasm 1.16.22 come from this repo's `node_modules`.
  esbuild 0.28.2 comes from the site's `node_modules/.bun`.

## Layers

| Engine   | Layer                             | Median ms (27 files) |    p10..p90 ms |   MB/s |
| -------- | --------------------------------- | -------------------: | -------------: | -----: |
| oxc      | parse                             |                 1.34 |     1.29..1.45 |  483.9 |
| oxc      | semantic                          |                 1.26 |     1.21..1.32 |  516.9 |
| oxc      | compress                          |                 4.80 |     4.59..5.10 |  135.3 |
| oxc      | mangle-semantic                   |                 1.01 |     0.96..1.05 |  643.1 |
| oxc      | mangle                            |                 0.19 |     0.17..0.21 | 3423.8 |
| oxc      | codegen                           |                 0.85 |     0.81..0.90 |  768.9 |
| swc-next | parse                             |                 1.05 |     1.01..1.15 |  616.9 |
| swc-next | semantic                          |                 0.77 |     0.73..0.79 |  844.3 |
| swc-next | minify (compress + mangle, fused) |                 4.78 |     4.48..5.06 |  136.1 |
| swc-next | compress-only                     |                 4.09 |     3.91..4.39 |  158.9 |
| swc-next | mangle-only                       |                 2.07 |     1.97..2.17 |  314.0 |
| swc-next | codegen                           |                 1.15 |     1.09..1.20 |  566.9 |
| terser   | parse                             |                39.48 |   37.57..42.94 |   16.5 |
| terser   | compress                          |               340.26 | 327.93..351.48 |    1.9 |
| terser   | scope                             |                15.51 |   14.79..16.79 |   41.9 |
| terser   | mangle                            |                35.42 |   33.34..39.80 |   18.3 |
| terser   | output                            |                22.48 |   20.39..24.99 |   28.9 |

What the layers say:

- Compression is the cost in every engine: 51% of oxc's 9.45 ms, 75% of
  terser's 453 ms, and 69% of swc-next's 6.97 ms for its fused minify layer.
- oxc spends 2.27 ms on two semantic passes. swc-next's fused traversal does
  compress plus mangle in 4.78 ms, about 0.7 ms more than compressing alone,
  where a separate mangle costs 2.07 ms. That gap is the case for sharing one
  analysis.
- oxc's mangler is the cheapest layer measured, 0.19 ms, because the semantic
  model it needs was built just before (and timed there).

## Whole pipelines

| Pipeline                                  | Median ms |  MB/s |
| ----------------------------------------- | --------: | ----: |
| oxc, sum of 6 layers (Rust)               |      9.45 |  68.8 |
| swc-next, parse + minify + codegen (Rust) |      6.97 |  93.2 |
| terser, sum of 5 layers                   |    453.16 |   1.4 |
| oxc-npm, whole call                       |      8.02 |  81.0 |
| esbuild transformSync                     |     31.89 |  20.4 |
| Bun.Transpiler, minify                    |      5.35 | 121.4 |
| Bun.build, minify                         |     18.29 |  35.5 |
| @swc/wasm minifySync (WebAssembly)        |     65.37 |   9.9 |
| terser minify_sync                        |    445.26 |   1.5 |

oxc through napi beats the same code layered in Rust by 1.4 ms. I think
that's mimalloc (napi's global allocator) against the system allocator here,
plus 6 timer reads per file, but I haven't measured either. esbuild's 31.89 ms
includes a round trip to its Go child process per file. @swc/wasm is
WebAssembly, so its 65 ms says nothing about native SWC.

## Bytes per layer

Brotli q11, summed over the 27 files. The sources compress to 187,972 B.

| Engine         | Parse + print | + compress | + compress + mangle |
| -------------- | ------------: | ---------: | ------------------: |
| oxc            |       107,925 |    106,217 |              96,734 |
| swc-next       |       107,975 |    105,592 |              96,579 |
| terser         |       107,698 |    105,119 |              96,050 |
| esbuild        |               |            |              98,112 |
| Bun.Transpiler |               |            |              98,459 |
| Bun.build      |               |            |              98,390 |
| @swc/wasm      |               |            |              96,232 |

Printing alone takes 43% off the sources. Compression takes another 1.6%
(oxc) to 2.4% (terser), and mangling another 8.5 to 8.9%. On these files,
mangling earns 3.5 to 5.6 times what compression does, for 13% of oxc's time
(both mangler layers) and 11% of terser's (scope plus mangle). The committed picks in the site's `config/minify-picks.json`
sum to 95,016 B, 1,034 B under terser alone, because each file keeps its best
of several pipelines.

## Controls

- **Every output behaves like its source.** This repo's vm oracle
  (`src/oracle.ts` `compare`) returns `same` for all 27 files from each of the
  9 engines above.
- **The oracle can fail.** Changing one string literal (`` `url` `` to
  `` `urk` ``) in oxc's `lens-boot.js` makes it return `different`.
- **The layered runs are the real engines.** oxc layered in Rust is
  byte-identical to npm oxc-minify 0.161.0 on 27/27 files, and terser layered
  through its AST API is byte-identical to `minify_sync` on 27/27. So the
  layer split didn't change what either engine does.
- **The harness sees a 2x slowdown.** `BENCH_PLANT=<engine>/<layer>` spins
  after that layer until its time doubles. A planted `oxc/compress` read 1.97x
  the baseline while the other oxc layers read 0.97 to 1.01x. A planted
  `terser/compress` read 1.92x, with the other terser layers at 0.93 to 1.17x.

## Limits

- Single-threaded and warm. Cold start, parallel runs, and memory weren't
  measured.
- Lexing isn't timed on its own. oxc 0.161.0 keeps its lexer constructor
  private even under the `benchmarking` feature, and swc-next's lexer module
  is private.
- swc-next has no options matching the site's oxc treeshake block, so its
  compress runs on its defaults plus `toplevel` for modules.
- The swc-next parse accepted the 9 export-carrying "scripts" without
  diagnostics when parsed as scripts during a smoke run. I didn't chase that;
  the numbers above parse them as modules.

## Parsers alone

`--bin parse` times only the parse and scope layers, for shave, oxc 0.161.0,
swc-next at `d6ede62a` and classic swc 48.1.1, by the method above. It reads
the `bench-corpus.json` run.ts writes:

```sh
CARGO_TARGET_DIR=tasks/bench/target cargo build --release --manifest-path tasks/bench/Cargo.toml --bin parse
tasks/bench/target/release/parse <out-dir>/bench-corpus.json parse.json
```

Measured 2026-12-08, median ms over the 27 files:

| Engine     | Parse | Scope |
| ---------- | ----: | ----: |
| swc-next   |  0.85 |  0.54 |
| oxc        |  0.98 |  0.99 |
| shave      |  2.12 |  0.84 |
| swc 48.1.1 |  4.09 |       |

`BENCH_PLANT=shave/parse` moved shave's parse to 4.16 ms, so the harness sees
a 2x change. The JS-hosted parsers (yuku, oxc raw transfer, acorn and others)
are timed in `~/noodling/parse-bench`, outside this repo.

### Parser hillclimb, 2026-12-08

Target: swc-next's 0.85 ms. Metric: minsum, each file's fastest of 40
iterations, summed, because machine load (load average 7 to 18) made the
median swing 5%. Each step ran paired against the kept binary, 5 alternating
runs, and had to keep the `astdump` output byte-identical over the corpus plus
`tasks/js/hard-cases.js` and `scope-cases.js`. A step stayed only when all its
paired runs beat the best's.

| Step | Change                                                             | Minsum, best to candidate | Verdict  |
| ---- | ------------------------------------------------------------------ | ------------------------- | -------- |
| 0    | baseline                                                           | 1.895                     |          |
| 1+3  | `memchr` over comment bytes; reserve AST tables from source length | 1.895 to 1.786            | kept     |
| 2    | one-token lookahead buffer                                         | +6.0%                     | reverted |
| 4    | box `Diagnostic` in `R`                                            | +5.1%                     | reverted |
| 5    | keywords packed into a `u64`                                       | +2.6%                     | reverted |
| 6    | 256-entry byte-class table for identifiers and blanks              | 1.824 to 1.637            | kept     |
| 7    | `x =>` decided after the parse, no `peek`                          | 1.643 to 1.588            | kept     |
| 8    | one shared stack for statement and argument lists                  | 1.596 to 1.509            | kept     |
| 9    | the same stack for template, paren and array lists                 | 1.501 to 1.467            | kept     |
| 10   | keyword match split by length first                                | +0.1%                     | reverted |
| 11   | string scan off the class table                                    | 1.469 to 1.444            | kept     |
| 12   | `TRIVIA` class bit: return from `skip_trivia` early                | 1.438 to 1.413            | kept     |
| 13   | `memchr3` for template text                                        | 1.416 to 1.405            | kept     |
| 14   | lexer error path `#[cold]`, out of `bump`                          | 1.408 to 1.376            | kept     |
| 15   | `unexpected` and `refuse` `#[cold]`                                | 1.390 to 1.330            | kept     |
| 16   | lexer `error` and `refuse` `#[cold]`                               | +2.2%                     | reverted |
| 17   | box `Diagnostic` again, after 14 and 15                            | +1.4%                     | reverted |
| 18   | skip `keyword()` unless 2 to 10 lowercase letters                  | +1.9%                     | reverted |

The climb stopped at 3 flat steps. Re-measured afterwards, least-loaded of 3
runs: shave parse 1.30 ms, oxc 0.88, swc-next 0.79 (scope: 0.75, 0.90, 0.51).
The lexer alone is 0.64 ms of shave's 1.30, so both halves need about a third
off to reach swc-next. The kept steps removed work (allocations, compares,
cold code on the hot path); the reverted ones moved code around, and their
losses are codegen and inlining shifts I didn't trace further.

### Lexer redesign, 2026-12-08

Same method. `/usr/bin/time -l` on the lexer-only engine, 1,200 iterations
less 200, put the lexer at 10.1M instructions and 2.1M cycles a pass: IPC 4.7
and 132 instructions a token. The lexer is bound by instruction count, so
steps that delete instructions win and steps aimed at branch misses don't.

| Step | Change                                                                     | Minsum, best to candidate    | Verdict  |
| ---- | -------------------------------------------------------------------------- | ---------------------------- | -------- |
| R1   | SWAR blank runs in `skip_trivia`                                           | 1.304 to 1.534               | reverted |
| L1   | one space, or a line feed and its spaces (`spaces_end`), skipped in `next` | 1.312 to 1.299               | kept     |
| L2   | `PUNCT` table and `IDENT_START` tested before `scan`, `scan` out of line   | +3.7%                        | reverted |
| L2b  | the same with `scan` left inlinable                                        | 1.296 to 1.275               | kept     |
| L3   | SWAR identifier scan (`ident_end`, `ident_parts`)                          | 1.275 to 1.249               | kept     |
| L4   | keywords in a 128-slot perfect hash                                        | -1.5%, then +1.6% on a rerun | reverted |
| L5   | SWAR string body scan (`string_stop`)                                      | 1.260 to 1.229               | kept     |
| L6   | `skip_trivia` out of line                                                  | +1.5%                        | reverted |
| L7   | `identifier` inlined into `next`                                           | 1.238 to 1.207               | kept     |
| L8   | `.` before a name skips `scan`                                             | -0.2%                        | reverted |

After L1, `skip_trivia` runs on 1,822 of 76,713 tokens. R1 lost because most
tokens have 0 or 1 blank before them, where the byte loop predicts well and the
SWAR chain puts 10 dependent operations before `pos`. L3 and L5 won because
identifier and string lengths vary, where the byte loop's exit does not
predict. `ident_parts` and `string_stop` each have a lane test against the
byte table, and a planted wrong class fails it.

Re-measured afterwards, least-loaded of 3 runs: shave parse 1.22 ms, oxc
0.87, swc-next 0.78. The lexer alone is about 0.57 ms; the parser is the other
0.65, so the lexer can't reach 0.85 by itself.

### Parser flattening, 2026-12-08

The machine ran at load 10 to 23, so minsum moved 2% between identical runs.
Each step was judged on instructions retired and cycles from `/usr/bin/time
-l`, min of 3 runs of 300 iterations, parse-only engine (`shave-parse`). An
A/A put the floor at 0.15% instructions and 1.5% cycles. A step stays when
instructions drop well past the floor and cycles don't rise past it.

| Step | Change                                                                              |   Instructions |       Cycles | Verdict                                                                        |
| ---- | ----------------------------------------------------------------------------------- | -------------: | -----------: | ------------------------------------------------------------------------------ |
| F1   | `#[inline(always)]` on `primary` and `left_hand_side`                               |         +1.42% |        +0.5% | reverted                                                                       |
| F2   | binary operators on an explicit `op_stack` in place of one call per level           |         -0.64% |        +0.1% | kept                                                                           |
| F3   | `#[inline(always)]` on `conditional` and `binary`                                   |         +0.10% |        +0.9% | reverted                                                                       |
| F4   | errors out of band: `Result<T, Failed>` with a zero-sized `Failed`                  |         -0.53% |        -2.8% | kept                                                                           |
| F5   | contextual words compared as bytes (`spells`)                                       |         -2.08% |        +0.1% | kept                                                                           |
| F6   | property, declarator and template-part lists on shared stacks                       |         -4.61% |        -4.1% | kept                                                                           |
| F7   | function, property, declarator, span and comment tables reserved from source length |         -2.08% |        -3.6% | kept                                                                           |
| F8   | pool lists of 4 or fewer pushed by loop, skipping `memmove`                         |         -0.80% |        -1.8% | kept                                                                           |
| F9   | `left_hand_side` inlined alone                                                      |         -0.22% |        -0.8% | reverted, inside noise                                                         |
| F10  | `scan` out of line                                                                  |         +2.08% |        +3.9% | reverted                                                                       |
| F11  | `bin_op` as a 256-entry table indexed by `Kind as u8`                               |         +0.77% |        -0.5% | reverted; third flat step                                                      |
| F12  | the table carries each operator's precedence, and `op_stack` keeps it               | +0.20%, +0.21% | -1.4%, -0.7% | reverted, inside noise (wall time -2.0% median, ranges overlap); climb stopped |

F1 to F4 were measured on the parse+scope engine, F5 onward on parse alone.
Parse-only work fell from 7.16G to 6.50G instructions per 300 passes (-9%),
and cycles from 1.416G to 1.276G (-10%). Inlining lost every time it was
tried (F1, F3), because `Lexer::next` and `bump` are already the shared
out-of-line hot code and copies of the chain grew the icache footprint. The
wins came from deleting work: memmove calls, Vec growth, string comparisons.

Precedence oracle: a 15-line file of mixed operators, `**` chains, `in`
inside `for` heads and arrow bodies dumps byte-identical to the old parser; a
planted left-associative `**` changes the dump.

Re-measured afterwards, least-loaded of 3 paired runs with the day's starting
binary: shave parse 1.92 to 1.06 ms, swc-next 0.80 in the same runs (1.32x).

### Scope climb, 2026-12-09

The `shave-scope` engine in tasks/bench parses each file once, untimed, and
times only `analyze`, so instructions retired price the scope pass alone.
`scopedump` prints `Scopes` in full for the corpus plus hard-cases.js and
scope-cases.js, as script and module; every step kept it byte-identical. The
meter is min of 5 runs of 300 iterations. An A/A gave 0.05 to 0.10% on
instructions; cycles swung up to 5% at load 50 to 140.

| Step | Change                                                                | Instructions |          Cycles | Verdict           |
| ---- | --------------------------------------------------------------------- | -----------: | --------------: | ----------------- |
| S1   | declare pattern names as found, no `Vec` per declarator               |      -13.83% |           -9.9% | kept              |
| S2   | `sort_unstable_by_key` on occurrences                                 |       +6.46% |           -1.4% | reverted          |
| S3   | one name table and a binding stack with an undo log, no map per scope |       -9.11% |           -8.2% | kept              |
| S4   | uses kept apart in walk order, declarations sorted alone, then merged |       -8.57% |          -14.5% | kept              |
| S5   | names of 15 bytes or fewer keyed as a packed `u128`                   |      -11.94% |           -2.7% | kept              |
| S6   | output tables and the name map reserved from source length            |      -14.98% |          -13.7% | kept              |
| S7   | `expr` loops on its last child, leaves dispatched in `expr_leaf`      | +4.6 to 4.9% | -12.8 to -15.8% | kept on wall time |
| S7b  | the S7 loop with one dispatch                                         |       -0.02% |           +0.1% | reverted          |
| S8   | merge by runs with `partition_point` and `extend_from_slice`          |       +2.48% |          +19.5% | reverted          |
| S9   | the innermost scope kept in a field                                   |       -0.94% |           -0.9% | kept              |
| S10  | a one-multiply hasher for the `u128` key                              |       -0.01% |           +3.4% | reverted          |

Scope work fell from 3.567G to 1.987G instructions per 300 passes (-44%).

S2 lost because driftsort finds the sorted runs that walk order leaves and
pdqsort does not. S4 rests on uses arriving in source order; a build that
panics when they don't wrote the full dump, and `merge_by_start` still sorts
them if a later walk change breaks that. S6 beat the allocation samples
because the name map's growth rehashed every name it held.

S7 is the one step where the meters split: 3 runs put instructions up 5% and
cycles down 13 to 16%. S7b took the same loop with one dispatch and came out
flat, so the loop did nothing; the split into `expr` and `expr_leaf` did. A
paired wall-time minsum of the scope layer decided it: S6 0.388 to 0.411 ms,
S7 0.323 to 0.338, no overlap. Two dispatch points giving the branch
predictor separate history is the likely cause; no branch counters were read.

`short_key_matches_text_equality` checks equal keys against equal text on
2,000 seeded names, the last one ending the source so the copy path runs. A
mask that drops a name's last byte fails it. Dropping the length byte does
not: identifiers hold no NUL, so the masked bytes alone tell them apart.

Re-measured afterwards, least-loaded of 3 paired runs with the climb's
starting binary: shave scope 0.735 to 0.335 ms, swc-next semantic 0.51 in the
same runs. Parse plus scope is 1.42 ms against swc-next's 1.33 (1.07x).
swc-next's semantic pass records more per symbol, so this compares cost, not
equal output.

### PGO probe, 2026-12-09

Profile-guided optimization through rustc's `-Cprofile-generate` and
`-Cprofile-use`, merged with the `llvm-profdata` from rustup's `llvm-tools`
for 1.100.0 (LLVM 23). Homebrew's LLVM 22 `llvm-profdata` refuses the raw
profiles: format 11 against its 10. The 27 corpus files split by alternating
index: 14 files (461 KB) to train on, 13 files (189 KB) held out to measure.

Trained on shave alone, held-out instructions for parse plus scope fell
12.0% (training files 12.7%), so the profile carries to files it never saw.
`astdump` and `scopedump` built with the profile match the baselines byte for
byte.

Trained on all three engines, minsum on the held-out files, 5 paired runs
(every run inside 0.006 ms of its median):

| Layer             | Plain |   PGO | Change |
| ----------------- | ----: | ----: | -----: |
| shave parse       | 0.292 | 0.209 |   -28% |
| shave scope       | 0.083 | 0.079 |    -5% |
| swc-next parse    | 0.227 | 0.172 |   -24% |
| swc-next semantic | 0.124 | 0.112 |   -10% |
| oxc parse         | 0.245 | 0.183 |   -25% |
| oxc semantic      | 0.231 | 0.197 |   -15% |

PGO speeds every engine by about the same share, so it moves shave's ratio
to swc-next only a little: parse 1.29x to 1.22x, parse plus scope 1.07x to
1.01x. The hand inlining steps that lost (F1, F3, F9, L2, L6, F10) were after
what PGO does from counts. Shipping it adds a build step and a profile that
goes stale as the code changes; neither is decided.

## Scored through the shipped pipeline, 2026-12-15

The site doesn't ship minifier output. It renames bindings for brotli, then
renames custom properties and class names across the whole tree. Earlier
comparisons set shave's raw output beside shipped files, which charged those
three steps to the compressor. `tasks/js/score.ts` puts every engine's output
through the same steps.

`tasks/corpus` held the inputs, frozen from site commit `551fa07fe`, for every
number on this page. It was refrozen at `c75c8e000` on 2026-12-19. `tuned` is
the 27 scripts shave was developed on. `heldout` is 59 inline page scripts that
nobody tuned it on.

Brotli q11 bytes over the files every engine took and the vm oracle passed:

| Engine               | Tuned raw | Renamed | Shipped | Held-out raw | Renamed |
| -------------------- | --------: | ------: | ------: | -----------: | ------: |
| shave                |    88,489 |  88,003 |  87,790 |       97,065 |  96,370 |
| terser               |    88,045 |  87,556 |  87,354 |       96,167 |  95,507 |
| swc                  |    87,843 |  87,356 |  87,100 |       96,281 |  95,696 |
| oxc                  |    88,403 |  87,926 |  87,822 |       96,785 |  96,052 |
| swc-next             |    88,198 |  87,655 |  87,535 |       96,785 |  96,122 |
| oxc, then terser     |    87,766 |  87,348 |  87,173 |       95,931 |  95,284 |
| swc, then oxc        |    87,720 |  87,147 |  87,025 |       96,133 |  95,500 |
| the site's own picks |    87,517 |  87,117 |  86,915 |              |         |

- Shipped, shave is 875 B (1.0%) behind the site's picks and 436 B behind
  terser. It beats only oxc, by 32 B, and it's last in the other 4 columns.
- The renamer and naming steps don't close the gap: shave trails terser by 444 B
  raw and 436 B shipped. The 244 B that `compress.ts` prints is against terser's
  defaults; this table uses the settings in `src/engines.ts`, which add a second
  compress pass.
- Shave does worse on scripts it wasn't tuned on. After renaming it's 0.5%
  behind terser on `tuned` and 0.9% on `heldout`.
- Adding shave to the portfolio saves 0 B, since shave alone is smallest on no
  file.

The largest shipped gaps to the best rival are lens.js (218 B), nav-pipes.js
(133) and lens-browser.js (94). Held out, they're pixel-peeper (200 B), access
(149) and lwe/dac (149).

Tuned totals cover 25 of 27 files, since shave refuses lens-tools.js and
notepad.js for block functions. Held-out totals cover 54 of 59. Shave refuses
horizon-1 for a getter, 3 scripts (horizon-9, fuse-1, knots-2) differ from
themselves under the oracle, and the oracle rejects horizon-12 for every engine.
Held-out sizes are per script; on the site they compress as part of a page.

### Climb from lens.js, 2026-12-15

The passes came from diffing shave's lens.js against terser's, with local names
blanked out. Held-out files were only ever summed.

Brotli's answer for one output is too noisy to judge a pass. Permuting the
one-letter names, which changes nothing else, moved the 25 tuned files across a
290 B range over 64 permutations. `tasks/js/climb.ts` compares two builds
permutation by permutation and prints the mean and its standard error. Each row
is measured against the row above it:

| Step                                                             |    Tuned | Held out | Kept |
| ---------------------------------------------------------------- | -------: | -------: | ---- |
| drop `return` and `continue` that jump where control goes anyway |  -54 ± 6 | -224 ± 6 | yes  |
| function declarations last in their function                     | -182 ± 6 |  -44 ± 5 | yes  |
| inline a single-use value past parts it can't affect             |  -69 ± 4 |  -62 ± 5 | yes  |
| `x==null?y:x` to `x??y`                                          |  -20 ± 4 |  -27 ± 2 | yes  |
| De Morgan where the negation is shorter                          |  -15 ± 5 |  -18 ± 6 | yes  |
| run to a fixed point (64 rounds, was 8)                          | -130 ± 5 |  -28 ± 2 | yes  |
| inline a function read once as a value                           | -101 ± 4 |  -33 ± 2 | yes  |
| function declarations first                                      | +301 ± 5 | +230 ± 6 | no   |
| constants on the left of comparisons                             |  +50 ± 9 |  -9 ± 12 | no   |
| `if(a){b;return}` to `if(a)return void b`                        |  +28 ± 4 |  +55 ± 6 | no   |
| `var` and expressions into a `for` head                          |  +15 ± 5 |  +57 ± 5 | no   |
| `==` for `typeof` comparisons                                    |   -4 ± 5 |  -12 ± 4 | no   |
| refold the source's own conditionals                             |   +5 ± 5 |  -12 ± 4 | no   |
| `if(a)if(b)x` to `if(a&&b)x`                                     |   +2 ± 5 |    0 ± 0 | no   |
| merge `a?x:b?x:y`                                                |   +2 ± 4 |    0 ± 0 | no   |
| templates with nothing to substitute, as strings                 |   -3 ± 1 |   +5 ± 4 | no   |
| count parentheses a dropped `!` takes with it                    |   +1 ± 2 |    0 ± 0 | no   |
| all kept steps                                                   | -571 ± 5 | -436 ± 6 |      |

Constants on the left used 12 permutations and the rest 64. The rejected rows
were measured at different points in the climb.

Through the shipped pipeline (`score.ts`), over the same 25 tuned files as the
table above, shave went from 87,790 B to 87,250 B. It now beats terser (87,354),
oxc (87,822) and swc-next (87,535), and trails swc (87,100), both two-engine
pipelines (87,025 and 87,173) and the site's picks (86,915). It's smallest on 4
files, and adding it to the portfolio saves 22 B. On held-out files, after the
binding renamer, it's 509 B (0.5%) behind terser and ahead of oxc by 41 B, over
55 files.

lens.js is still 95 B behind the best rival, down from 218. The extra rounds cost
time: lens.js takes 27 ms, up from 12 ms, because each round moves at most one
function and reruns scope analysis.

`x??y` differs from `x==null?y:x` for one value, `document.all`, which no script
in the corpus reads. The dialect doesn't refuse it yet.

### Climb from the inline scripts, 2026-12-16

The 59 held-out scripts were split to find out why shave does worse on inline
code. A hash of the page path puts 40 scripts in `study`, which may be read, and
19 in `heldout`, which is still only summed. Scripts from one page stay
together. Held-out numbers above cover all 59, so they don't compare with these.

In `study`, 2 scripts held 46% of the raw bytes shave had over terser. Both name
their layout constants (`var BW=132`) and read them all over. Shave kept the
names. The methods match the climb above, 64 permutations each:

| Step                                         |   Tuned |    Study | Held out | Kept |
| -------------------------------------------- | ------: | -------: | -------: | ---- |
| `a?x=b:x=c` to `x=a?b:c`                     |  -8 ± 5 |   -7 ± 2 |   -5 ± 4 | yes  |
| wrap early exits in a second phase           | -20 ± 5 |  -21 ± 2 |   -9 ± 1 | yes  |
| copy short numbers into reads, fold integers | -10 ± 6 | -196 ± 3 | -254 ± 6 | yes  |
| the same without the second phase            | -10 ± 5 |  -12 ± 1 | -147 ± 5 | no   |
| `undefined` to `void 0`                      | +18 ± 5 |   +1 ± 2 |   +2 ± 4 | no   |
| `!function(){}()` for `(function(){}())`     | +23 ± 5 |   -5 ± 3 |  +11 ± 3 | no   |
| `a===b?!0:c` to `a===b\|\|c`                 |   0 ± 0 |   -5 ± 2 |    0 ± 0 | no   |
| `var` into a `for` head (again)              |  +8 ± 5 |  +12 ± 2 |  +41 ± 3 | no   |
| `==` for `typeof` comparisons (again)        |  -5 ± 5 |  -12 ± 1 |   +7 ± 4 | no   |
| all kept steps                               | -37 ± 5 | -223 ± 3 | -267 ± 6 |      |

The second phase is there because the fold that turns `if(!x)return;rest` into
`if(x){rest}` moved declarations off the top of the function, where the constant
copier looks for them. Moving `var` into loop heads saves 517 raw bytes and
costs 61 compressed.

`score.ts`, brotli q11 bytes. Shipped for `tuned`, renamed for the others:

| Engine               | Tuned (25) | Study (37) | Held out (19) |
| -------------------- | ---------: | ---------: | ------------: |
| shave                |     87,170 |     39,377 |        57,476 |
| terser               |     87,354 |     39,334 |        57,449 |
| swc                  |     87,100 |     39,449 |        57,529 |
| oxc                  |     87,822 |     39,742 |        57,607 |
| oxc, then terser     |     87,173 |     39,268 |        57,298 |
| swc, then oxc        |     87,025 |     39,365 |        57,413 |
| the site's own picks |     86,915 |            |               |

Held out, shave is 27 B behind terser and ahead of swc by 53 B. Each total is one
brotli sample, so gaps that small could flip with a different renaming. On
`tuned`, adding shave to the portfolio still saves only 21 B. lens.js takes 36 ms
to minify.

Constants declared in a module are copied into its exported functions. A module
in an import cycle could call one before the constant is set, and would now see
the number instead of an error. The fuzzer doesn't build modules.

### Climb toward swc, 2026-12-17

Shipped, shave trailed swc by 70 B over the 25 tuned files. The passes came from
diffing shave's output against swc's with local names blanked out, after
checking each idea against the two tables above. Each step was measured
against the build before it, over 64 renamings:

| Step                                             |    Tuned |   Study | Held out | Kept |
| ------------------------------------------------ | -------: | ------: | -------: | ---- |
| `let` for a `const` nothing writes               |  -94 ± 2 | -10 ± 1 |  -53 ± 4 | yes  |
| `Error(x)` and `Array(n)` without `new`          |  -39 ± 5 | -17 ± 1 |   -7 ± 4 | yes  |
| `"u">typeof x` for `typeof x!=="undefined"`      |   -2 ± 0 | -10 ± 1 |   -6 ± 2 | yes  |
| `catch{}` when nothing reads the error           |  -21 ± 5 |  -1 ± 1 |   +8 ± 4 | no   |
| copy number arguments into a called function     |  -35 ± 1 |   0 ± 0 |  +11 ± 1 | no   |
| `a?a:b` to `a\|\|b`                              |   -4 ± 1 |   0 ± 0 |    0 ± 0 | no   |
| `if(a)return;if(b)return;` to `if(a\|\|b)return` |  -11 ± 5 |   0 ± 0 |   -1 ± 1 | no   |
| all kept steps                                   | -134 ± 5 | -37 ± 2 |  -75 ± 5 |      |

A step is kept when it helps at least 2 sets and hurts none. Each rejected step
helped `tuned`, the set its idea came from, and nothing else.

`score.ts`, brotli q11 bytes over the files every engine took:

| Engine               | Tuned renamed | Tuned shipped | Study (37) | Held out (19) |
| -------------------- | ------------: | ------------: | ---------: | ------------: |
| shave                |        87,290 |        87,126 |     39,356 |        57,426 |
| terser               |        87,556 |        87,354 |     39,334 |        57,449 |
| swc                  |        87,356 |        87,100 |     39,449 |        57,529 |
| oxc, then terser     |        87,348 |        87,173 |     39,268 |        57,298 |
| swc, then oxc        |        87,147 |        87,025 |     39,365 |        57,413 |
| the site's own picks |        87,117 |        86,915 |            |               |

Renamed, shave is 66 B smaller than swc. Shipped, it's 26 B larger, because the
site's custom-property and class renames take 256 B off swc's output and 164 B
off shave's. Each of those totals is one brotli sample, and averaged over
permutations the shipped gap is a tie (next section). Held out, shave is 23 B
smaller than terser. Shave alone is
smallest on 5 tuned files, and adding it to the portfolio saves 24 B. lens.js
takes 37 ms to minify.

The new fuzz generator found a bug that was already on `main`. A string statement
after a `var` that later folded away moved to the top of its function and
became a directive: `var l=[];"use strict";` turned the function strict. Shave
now drops string statements past the prologue, since they do nothing there.
Taking that out makes 335 of 3,000 fuzzed programs differ.

### Shipped gap to swc, 2026-12-18

The 26 B shipped gap above was one brotli sample per engine. Averaged over the
64 permutations of one-letter names that `climb.ts` uses, shave's shipped
`tuned` total is 1 ± 7 B larger than swc's: a tie. `score.ts` now prints that
average for shave against every rival, from `permute.ts`, which `climb.ts`
shares.

The custom-property and class renames make the same edits in both engines'
output, down to the same new names, and remove the same raw bytes. Averaged,
they save 397 B on swc's output, 346 B on shave's and 343 B on terser's. lens.js
accounts for half of that difference (137 B on swc's output, 111 B on shave's).
The swing in single samples is larger: on `nav-pipes.js` the one edit,
`"axp-pipes"` to `"f3"`, cost shave's sample 45 B and swc's 3 B, in the same
context, and averaged it saves both about 1 B.

The climb's measure, renamed bytes, carries through the renames. Over the
3 passes of the climb toward swc, shave's averaged renamed total fell 121 ± 7 B
and its shipped total 113 ± 6 B. So a pass doesn't need judging on shipped
bytes, and nothing in shave makes the renames save less. swc's extra saving
comes from how brotli prices its layout, which I didn't trace further.

Averaged, shave minus each rival, brotli q11 bytes:

| Rival                | Tuned shipped | Study renamed | Held out renamed |
| -------------------- | ------------: | ------------: | ---------------: |
| terser               |      -286 ± 6 |        -7 ± 4 |          -69 ± 6 |
| swc                  |        +1 ± 7 |      -108 ± 4 |          -79 ± 6 |
| oxc, then terser     |       -27 ± 6 |       +86 ± 4 |         +108 ± 6 |
| swc, then oxc        |       +67 ± 6 |       -17 ± 4 |            0 ± 7 |
| the site's own picks |      +208 ± 6 |               |                  |

On `study`, one sample put shave 22 B behind terser, and the average puts it
7 B ahead.

### Climb toward oxc, then terser, 2026-12-18

Averaged, oxc then terser beat shave by 86 ± 4 B on `study` and 108 ± 6 B on
`heldout`, and trailed it by 27 ± 6 B on `tuned` as shipped. Its outputs were
645 raw bytes smaller over the 39 `study` scripts. Shave printed every number
as the source spelled it (`0.153`, `2.360`, `1000000`) and every string in its
source quote, escapes included (`"<p class=\"note\">"`).

`climb.ts` judged passes on raw output, and every file the site ships goes
through `renameForBrotli` first. On this climb the two disagreed in sign, so
`climb.ts` now measures after the renamer. Its first run reproduced the split
below to the tenth of a byte. A run takes 42 s.

| Step                                                 | Measured on |       Tuned |       Study |    Held out | Kept |
| ---------------------------------------------------- | ----------- | ----------: | ----------: | ----------: | ---- |
| shortest number spelling, after the other passes     | renamed     |  +0.2 ± 5.6 | -35.9 ± 2.4 | -34.1 ± 5.5 | yes  |
|                                                      | raw         | -22.2 ± 5.2 | -11.1 ± 1.9 | -11.9 ± 5.1 |      |
| requote strings to the quote with fewer escapes      | renamed     |       0 ± 0 | -14.4 ± 1.4 |  +9.2 ± 2.0 | no   |
|                                                      | raw         |       0 ± 0 | -26.0 ± 0.9 |  -6.6 ± 1.7 |      |
| print `new X` for `new X()` below member level       | renamed     | -16.6 ± 5.7 | -10.9 ± 1.2 | +35.2 ± 4.0 | no   |
|                                                      | raw         |  -7.7 ± 4.4 |  -9.2 ± 0.6 |  -6.9 ± 4.0 |      |
| shortest number spelling before the other passes too | raw         |  +6.0 ± 1.0 |       0 ± 0 |       0 ± 0 | no   |
| `a["name"]` to `a.name`                              | raw         |  +2.8 ± 4.3 |  -1.6 ± 0.6 |       0 ± 0 | no   |
| requoting prefers `"` on a tie                       | raw         |  -2.9 ± 1.3 | +24.5 ± 2.2 | -11.6 ± 4.7 | no   |

The last 3 were judged on raw output before the measure changed, so a rerun
on renamed output could keep one of them. The number pass rewrites the text of
the literal and never goes through a double: `0.50` to `.5`, `1000000` to
`1e6`, `0xff` to `255`, with legacy octal and hex above 2^53 left alone.

`score.ts`, shave minus oxc then terser, averaged: `tuned` shipped -34 ± 7 B,
`study` +54 ± 4 B, `heldout` +74 ± 5 B. Most of what's left is spellings this
table and the earlier ones rejected: `var` joined into `for` heads,
`!function(){}()`, and `catch{}`.

The fold fuzzer now covers long number spellings, strings with escaped quotes
and `new` with no arguments as a value, an object and a callee. The final build
had 0 differences in 20,000 programs (seeds 61 and 62). Broken builds were
caught: a number pass with its decimal point one place off made 492 of 3,000
programs differ, requoting that forgot to escape the new quote 28, and `new X`
printed without `()` as an object or callee 136. The fuzzer also stopped being
reproducible: its constants generator shuffled with `sort(() => random() - 0.5)`,
which calls the comparator a varying number of times, so one seed gave
different programs from run to run. It shuffles with Fisher-Yates now, and 3
runs of seed 61 give the same 3,000 programs.

### Rejected steps rerun on renamed output, 2026-12-18

The 3 steps the climb above rejected on raw output, rerun with `climb.ts`
measuring after `renameForBrotli`:

| Step                                           |      Tuned |       Study |    Held out | Kept |
| ---------------------------------------------- | ---------: | ----------: | ----------: | ---- |
| `a["name"]` to `a.name`                        | -9.1 ± 5.0 | -13.9 ± 0.8 |       0 ± 0 | yes  |
| shortest number spelling before the passes too | +2.9 ± 1.0 |       0 ± 0 |       0 ± 0 | no   |
| `"` for `'` on a tie, alone                    | +3.3 ± 1.5 | +46.4 ± 2.9 | +10.8 ± 4.5 | no   |
| `"` on a tie, with requoting to fewer escapes  | +3.3 ± 1.5 | +33.9 ± 3.0 | +21.6 ± 4.7 | no   |

On raw output `a["name"]` read +2.8 ± 4.3 on `tuned`. It applies to an ASCII
identifier name with no escapes, reserved words included, so `o["catch"]`
becomes `o.catch` and `o["1a"]` and `o["\x61"]` stay. `score.ts`, shave minus
oxc then terser: `tuned` shipped -42 ± 7 B, `study` +40 ± 4 B, `heldout`
+74 ± 5 B. The fuzzer's new case for bracketed keys made 91 of 3,000 programs
differ when the check let a name start with a digit, and 91 when it let a
backslash through; the final build had 0 differences in 20,000.

### Older rejected steps rerun on renamed output, 2026-12-18

The climbs of 12-15, 12-16 and 12-17 rejected 17 steps on raw output. None of
their code was committed, so 7 were written again behind a switch and climbed
in one build after `renameForBrotli`, all against the same baseline:

| Step                                             |       Tuned |       Study |    Held out | Kept |
| ------------------------------------------------ | ----------: | ----------: | ----------: | ---- |
| `==` for `typeof` comparisons                    | -14.0 ± 5.9 | -15.0 ± 1.2 |  -2.6 ± 4.2 | yes  |
| `a?a:b` to `a\|\|b`                              |  -4.5 ± 1.5 |       0 ± 0 |       0 ± 0 | no   |
| `a===b?!0:c` to `a===b\|\|c`                     |       0 ± 0 |  -3.3 ± 1.9 |       0 ± 0 | no   |
| `catch{}` when nothing reads the error           | -14.1 ± 5.9 |  +5.6 ± 1.6 |  +1.4 ± 4.6 | no   |
| `!function(){}()` for `(function(){}())`         |  -8.5 ± 5.4 | +20.5 ± 3.8 |  -6.3 ± 3.3 | no   |
| `undefined` to `void 0`                          | +26.8 ± 5.8 | +13.3 ± 2.2 |  -3.1 ± 4.3 | no   |
| templates with nothing to substitute, as strings | +13.8 ± 0.6 |  +3.4 ± 0.7 | +13.4 ± 3.6 | no   |

The `typeof` step runs after the other passes, where it was measured. The
other 10 weren't rebuilt. 4 lost 15 B or more on a set where they'd need to
gain: function declarations first, constants on the left, `return void b`, and
`var` into a `for` head (rejected twice). 3 changed 2 B or less on raw output
(`if(a)if(b)`, `a?x:b?x:y`, parentheses after a dropped `!`). Merging
`if(a)return` saved 11 B on `tuned` alone, the shape `a?a:b` just lost with.
Copying number arguments and refolding the source's conditionals were larger
passes than a rerun justified.

`score.ts`, shave minus oxc then terser: `tuned` shipped -58 ± 6 B, `study`
+30 ± 4 B, `heldout` +72 ± 6 B. The fold fuzzer gains strict comparisons of a
number with a string; a build that loosened every comparison with a string made
57 of 3,000 programs differ, and the final build had 0 differences in 20,000.

### Held-out gap to oxc, then terser, and Bun 1.5's brotli, 2026-12-18

Bun on this machine went from 1.4.x to 1.5.0 at 18:16 (the binary's change
time), and 1.5.0 replaced the C brotli with a Rust encoder. With byte-identical
shave output on all 86 corpus scripts, `climb.ts` measured 448.4 ± 5.6 B more
on `tuned`, 134.8 ± 4.8 B more on `heldout` and 40.5 ± 3.7 B less on `study`
than the 17:53 baseline. Every number above this section was measured under the
old encoder. `climb.ts` now saves the Bun version and revision with a baseline
and refuses to compare against another.

`score.ts` on `main` under 1.5.0 moved the standings more than any pass in
these climbs. Shave minus oxc then terser, averaged:

| Set             | Bun 1.4.x | Bun 1.5.0 |
| --------------- | --------: | --------: |
| `tuned` shipped |   -58 ± 6 |   +37 ± 6 |
| `study`         |   +30 ± 4 |   +36 ± 3 |
| `heldout`       |   +72 ± 6 |    +6 ± 4 |

`heldout` can't be read, so the passes came from diffing `study` against oxc
then terser, and each was climbed under 1.5.0 against one baseline:

| Step                                                       |       Tuned |       Study |   Held out | Kept |
| ---------------------------------------------------------- | ----------: | ----------: | ---------: | ---- |
| `if(!a)x;else y` to `if(a)y;else x`                        | -19.6 ± 3.4 | -16.9 ± 1.4 | -3.6 ± 0.6 | yes  |
| also flip `!=` and `!==` tests in if-else and conditionals | -19.6 ± 3.4 |  -9.7 ± 1.4 | -3.6 ± 0.6 | no   |
| `"s"==typeof x`, string first                              | -20.6 ± 3.3 | -19.0 ± 1.1 | +5.2 ± 3.1 | no   |
| the same, on top of the swap                               | +23.2 ± 3.3 | -20.6 ± 1.3 | +5.2 ± 3.1 | no   |

The string-first step changes 2 raw bytes on `tuned` and swung 44 B there
depending on the build under it, which is `renameForBrotli` settling on
different names; the ± covers name permutations only. After the swap,
`score.ts` reads `tuned` shipped +16 ± 5 B, `study` +22 ± 3 B and `heldout`
+3 ± 4 B. The rest of the `study` diff is spellings already rejected: `var` in
`for` heads, `!function(){}()`, `catch{}`, requoting, and `new X`.

A build that dropped the `!` without swapping the branches made 213 of 3,000
fuzzed programs differ; the final build had 0 differences in 20,000 (seeds 61
and 62).

### The renamer's own noise, 2026-12-18

`renameForBrotli` is a greedy search, so where it ends depends on the names it
starts from, and the 64 permutations were applied after it. They never saw
that variance. `shuffleNames` makes a placebo: the same program with its
renameable names shuffled among names of the same length, so the raw bytes
don't move. Renaming each file from 16 such starts, then averaging over the 64
permutations, gave these totals under Bun 1.5.0 on `main`:

| Set       | Standard deviation over 16 starts | Range |
| --------- | --------------------------------: | ----: |
| `tuned`   |                            28.0 B |  95 B |
| `study`   |                            13.5 B |  42 B |
| `heldout` |                            18.0 B |  63 B |

A climb renamed each build once, so a difference carried about √2 times that
on top of the printed ±, around 40 B on `tuned`. Today's kept steps, rerun from
their commits with 16 starts each:

| Step                     | Tuned        | Study       | Held out    | `tuned`, start 0 only |
| ------------------------ | ------------ | ----------- | ----------- | --------------------: |
| shortest number spelling | -43.6 ± 7.6  | -19.7 ± 5.1 | -24.1 ± 6.0 |                 -33.0 |
| `a["name"]` to `a.name`  | +4.1 ± 10.8  | -2.2 ± 5.3  | 0.0 ± 6.6   |                 -43.5 |
| `typeof` with `==`       | -15.3 ± 12.1 | -15.4 ± 4.6 | +2.0 ± 6.5  |                 +38.2 |
| `if(!a)x;else y` swap    | +0.4 ± 10.0  | -26.9 ± 4.5 | -4.0 ± 6.4  |                 -19.6 |

Only the number pass helps 2 sets. `a.name` measures nothing on any set, and
the `typeof` step and the swap each help `study` alone. `climb.ts` now renames
from 16 starts and compares the means as independent samples; start 0 is
shave's own naming. Run against the swap's baseline, the pre-swap build read
-0.4 ± 10.0, +26.9 ± 4.5 and +4.0 ± 6.4, the rows above reversed. A run takes
102 s, up from 42.

The three steps that helped `study` alone were reverted, leaving the compressor
byte-identical to the number pass's commit. Against the swap's baseline the
reverted build reads +10.8 ± 8.5 B on `tuned`, +44.5 ± 5.2 on `study` and
+2.0 ± 6.5 on `heldout`: the reverts give back about 45 B of `study` for
nothing measurable elsewhere. `score.ts` still renames each file once, so its
spreads leave out the renamer's noise.

### `score.ts` over 16 starts, 2026-12-18

`score.ts` now renames every engine's output from the same 16 starting namings
as `climb.ts`, runs the site's custom-property and class renames once per start
for `tuned`, and ranks shave against each rival by the mean over starts. `site`
replays the committed picks, which are what ships, so it stays one sample. The
same shave build, ranked both ways (shave minus each rival):

| Rival, set                       | One rename | 16 starts |
| -------------------------------- | ---------: | --------: |
| oxc then terser, `tuned` shipped |    +29 ± 5 |   +2 ± 10 |
| swc, `tuned` shipped             |    +70 ± 5 |  +20 ± 10 |
| swc then oxc, `tuned` shipped    |   +101 ± 6 |  +30 ± 10 |
| site, `tuned` shipped            |   +211 ± 5 |  +211 ± 5 |
| oxc then terser, `study`         |    +50 ± 3 |   +63 ± 4 |
| oxc then terser, `heldout`       |     -3 ± 4 |   +20 ± 5 |

`site` is the control: it is one fixed sample either way, and it didn't move.
On `tuned` shave and oxc then terser now tie, and on `heldout` shave trails it
by 20 B where one rename read 3 B ahead. A run takes 672 s.

### `var` into a `for` head, a third time, over 16 starts, 2026-12-18

`oxc` then `terser` moves a `var` into the next loop's head
(`var n=f(),r;for(r=0` to `for(var n=f(),r=0`), and on the study files with the
largest gaps it was the most common difference left. The step was rejected
twice under the single-rename measure, whose ± left out the renamer's own
noise, so it ran again over 16 starts. The merge ran only in a last fold, after
the constant copier and the inliner, which look for declarations at the top of
a function. Against `main` (brotli, mean over starts):

| Variant                                                 | Raw (B)        |      Tuned |       Study |    Held out | Kept |
| ------------------------------------------------------- | -------------- | ---------: | ----------: | ----------: | ---- |
| `var` and expressions into `for` heads, `while` too     | -106/-174/-242 | +6.1 ± 9.8 | +10.7 ± 5.0 | +36.8 ± 6.6 | no   |
| the same, minus `var` into a head that is already `var` | -2/-4/-1       | -1.1 ± 7.3 |  -1.6 ± 5.6 |  +4.7 ± 6.3 | no   |
| expressions only                                        | 0/0/0          |  0.0 ± 6.9 |   0.0 ± 5.6 |  +4.2 ± 6.2 | no   |

Nearly all the raw saving is one shape, a `var` joined to a head that is already
`var`, and it costs brotli bytes. A guess I haven't measured: it breaks the
repeated `for(var r=0;r<` that brotli otherwise matches. The fold fuzzer caught
each of 3 planted bugs in the merge (48, 1,490 and 41 of 3,000 programs) and
found 0 differences in 20,000 with it correct.

Its new loop shapes also found a mangler bug: a `var` inside a block that
holds a `let` could get the `let`'s name, and the output failed to parse. PR 20
fixed it; the site's output didn't change.

### Best of K starting namings, 2026-12-19

Each file of shave and of `oxc` then `terser` was renamed from 16 starting
namings, and the start with the fewest exact brotli bytes was kept. Sums over
each set, in bytes; the gap is shave minus `oxc` then `terser`:

| Set       | Shave, start 0 | Shave, best of 16 | oxc then terser, start 0 | oxc then terser, best of 16 | Gap, start 0 | Gap, best of 16 |
| --------- | -------------: | ----------------: | -----------------------: | --------------------------: | -----------: | --------------: |
| `tuned`   |         87,692 |            87,571 |                   87,671 |                      87,559 |          +21 |             +12 |
| `study`   |         44,602 |            44,489 |                   44,502 |                      44,397 |         +100 |             +92 |
| `heldout` |         57,575 |            57,467 |                   57,579 |                      57,486 |           -4 |             -19 |

Picking the best of 16 saves 108 to 121 B per set for shave and 93 to 112 B
for `oxc` then `terser`, so it lowers whatever the site ships without closing
the gap between them. Judged by the mean over permutations instead of the exact
bytes, shave's saving falls to 106, 46 and 25 B: most of it comes from which
letter landed on which name. `tuned` here is the renamed stage; the site's
class and custom-property renames run after it, and this didn't measure
whether the saving survives them. These are 39 study files, where `score.ts`
sums the 37 every engine took.

### Called functions turned into sequences, 2026-12-19

The 5 tuned files with the largest gaps to the best rival (`nav-pipes.js`,
`lens.js`, `nav-run.js`, `tooltip.js`, `nav.js`, 273 of the 377 B tuned gap)
share one shape: shave leaves more functions called on the spot with arguments.
It leaves 36 across the 5 files, swc 16, and oxc then terser 23. Two other
differences turned out to be single-file: joined string literals only in
`tooltip.js` (8 left), and calls with number arguments only in `nav-pipes.js`
(3 left).

The step rewrote `f(function(a,b){var c=g(a);return c+b}(x,y))` to
`f((a=x,b=y,c=g(a),c+b))` and declared `a`, `b` and `c` in the enclosing
function. It applied only to a body of `var`s and expressions ending in one
`return`, with plain parameters, no nested function, no `this` outside an
arrow, every name assigned before it's read, and no name shared with the
enclosing function. Against `main` (brotli, mean over 16 starts):

| Step                           | Raw (B)       |       Tuned |       Study |    Held out | Kept |
| ------------------------------ | ------------- | ----------: | ----------: | ----------: | ---- |
| calls with a body to sequences | -108/-159/-91 | +39.6 ± 9.9 | +12.4 ± 5.5 | +68.8 ± 7.6 | no   |

It saves raw bytes and costs brotli bytes on every set. A guess I haven't
measured: each hoisted name is live across the whole enclosing function, so the
mangler can't reuse the short names the called function's scope used to free,
and `a=x,` repeats less than the `function(a,b){` brotli already matches.

The fold fuzzer found 0 differences in 30,000 programs with the step correct.
Removing each guard was caught: read order 5, the per-round `touched` set 1
(seed 73), a `var` with no value 1,323, the name clash 37, and nested closures
1,345, each of 10,000. The step and its fuzz shapes were reverted with it.

### Arguments substituted into a parameter read once, 2026-12-19

The narrower follow-up to the step above keeps every name inside the called
function: when a parameter is read once and never written, its argument takes
the read's place, and both drop from the call. `(function(a){return a+1})(7)`
becomes `(function(){return 7+1})()`, which the arithmetic fold then makes
`return 8`. A constant moves anywhere. A local name with one declaration and no
writes (`steady`) moves to any read outside a nested function, since a `var`
read by a closure before its declaration runs sees `undefined`. Anything else
moves only when `reach` gets to the read first and every later argument has no
effect. No moving argument may read a name the callee declares, and only an
arrow's argument may read `this`. Against `main` (brotli, mean over 16 starts):

| Step                         | Raw (B)    |      Tuned |      Study |   Held out | Kept |
| ---------------------------- | ---------- | ---------: | ---------: | ---------: | ---- |
| single-read argument to read | -16/-6/-28 | +1.8 ± 9.9 | +4.8 ± 5.2 | +3.2 ± 6.3 | no   |

Every delta sits inside its noise, so it helps no set. The step rarely fires:
38 calls with arguments are left in the 5 files, against 36 on `main` at the
diagnosis. Most of their parameters are read 2 or more times. Where one is read
once, a global read first blocks `reach` (`32-Math.max(0,Math.min(100,t))`), or
the read sits in a closure (`.then(n=>n.toggle(e,t))`).

So the calls with arguments aren't one cause the compressor can remove a piece
at a time: the hoisting step costs brotli bytes, and the step that keeps names
local reaches too few calls to show. The 377 B tuned gap needs another lead.

The fold fuzzer found 0 differences in 30,000 programs with the step correct
(seeds 81 to 83). Removing each guard was caught, of 10,000 programs: the
callee-declared name 172, nested closures 1,594, `this` 140, later arguments
with effects 216, and `reach` 643. The step and its fuzz shapes were reverted.

### Bare keys and raw non-ASCII, 2026-12-19

A token diff of swc against shave on `lens.js` turned up 2 rewrites every rival
makes and shave didn't: writing a quoted key that's an identifier name bare
(`{"a":1}` to `{a:1}`), and writing a non-ASCII escape in a string as the
character (`"\u00b7"` to `"·"`, 2 bytes of UTF-8 against 6). Both are
spellings, so they live in `compress/spelling.rs`. A key stays quoted unless
it's an ASCII identifier name with no escapes. An escape stays when it's ASCII,
a line or paragraph separator, the byte order mark or a surrogate half, and an
escaped backslash is copied whole so `\\u00b7` keeps its meaning. Against
`main` (brotli, mean over 16 starts):

| Step                        | Raw (B)        |       Tuned |      Study |    Held out | Kept |
| --------------------------- | -------------- | ----------: | ---------: | ----------: | ---- |
| raw non-ASCII alone         | -45/-5/-10     | -17.5 ± 9.9 | +4.1 ± 5.6 |  +3.4 ± 7.0 | no   |
| bare keys and raw non-ASCII | -123/-59/-1082 | -32.3 ± 8.4 | +6.2 ± 5.5 | -34.2 ± 6.5 | yes  |

Together they help tuned and held out, and study's +6.2 sits inside its noise.
Study holds 1 escape, so its cost is the keys'. Held out's 1,082 raw bytes are
nearly all keys.

The fold fuzzer found 0 differences in 30,000 programs (seeds 91 to 93) with
new shapes for both. Removing each guard was caught, of 10,000 programs: a
digit first in a key 397, any character in a key 397, the escaped-backslash
copy 78, and the hex-digit check, whose removal panics on `\u{e9}`.
Two guards no fuzz run can catch, because the engine accepts both spellings:
the line and paragraph separators, which strings may hold raw since ES2019,
and ASCII escapes, kept only because `\x22` raw would end the string.
