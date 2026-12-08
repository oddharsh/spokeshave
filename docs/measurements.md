# Measurements

All on aadhar.sh's 27 client scripts at site commit 96a4a119 (2026-11-21), inputs = the build's
`.src.js` twins, brotli q11, Bun 1.4.4, oxc-minify 0.159.0, @swc/wasm 1.16.22 (byte-identical to @swc/core 1.16.22 on this corpus), terser 5.51.2.

## Bytes

|                                                       |                   brotli |
| ----------------------------------------------------- | -----------------------: |
| oxc alone (what the site shipped)                     |                  131,404 |
| spokeshave, smallest candidate that passes the oracle | 129,364 (-2,040, -1.55%) |

Winning pipeline by file: swc>oxc 12, oxc>terser 9, swc 4, bun 1, oxc 1.
Bun's output lost the marker on tooltip.js; Bun won only lens-markdown.js (5 B).

## Oracle

- False positives: 0 of 27 oxc outputs disagree with their source.
- Sensitivity: 36 of 213 seeded mutants of oxc output caught (17%): `===` to `!==` 12/72,
  `&&` to `||` 17/78, a string literal's first letter 7/63. Most island code sits behind DOM
  state the stubs never produce, so most mutants land in code that never runs.
  Steps: 13% (3 worlds) -> 13% (callback cap 400 -> 4,000) -> 17% (one-item lists).

## Time

Cold, per file, every candidate plus the oracle: 62 ms (dotfiles.js) to 788 ms (lens.js);
pretext.lib.js 25.9 s, because its trace hits the effect cap in every world.

## Browser-level check (aadhar.sh, 2026-11-21)

aadhar.sh's `tools/check-minify-diff.ts` loads all 77 manifest pages in headless Chrome, with the
clock, the page's Math.random and the Worker's Math.random fixed. It walks each page through load,
Ctrl-K, typing, Escape and clicks on up to 15 visible controls, and saves the DOM after every
step plus the console, uncaught errors and requests. Two more records of the oxc build are the
noise control: a reading on which the oxc records disagree (a measured timing, a server timestamp,
fresh crypto keys, an animation frame) is left out.

| comparison                           | pages that differ | readings compared | left out as noise |
| ------------------------------------ | ----------------: | ----------------: | ----------------: |
| oxc vs oxc, 1 control (false alarms) |           2 of 77 |               938 |                31 |
| spokeshave vs oxc, 2 controls        |           0 of 77 |               936 |                43 |

Both false alarms are timing: a requestAnimationFrame dot at 160px vs 148px, and a "rested 1 ms"
vs "0 ms" readout. One control is not enough, so the site runs two.

Sensitivity: 32 of 55 seeded mutants of the oxc build's assets caught (58%), against 17% for the
vm oracle. `===` to `!==` 16/28, `&&` to `||` 9/15, a string literal 7/12. Every mutant of lens,
photos-view, md-to-html and serendipity was missed: their pages render from data the local
harness doesn't have (empty KV, R2 and D1), or need input the walk doesn't type.

## Parsers (aadhar.sh, 2026-12-08)

What the census and the renamer would gain from a faster parser. The inputs come from site
commit 9f11a91's build. The census corpus is the 313 script units the class census parses
(3.0 MB: staged `.js`, Worker `.ts` stripped by amaro, inline `<script>` bodies). The renamer
corpus is the 27 client scripts after oxc-minify (273 KB). Each cell ran in a fresh process:
3 warm-up rounds, then the median of 8 rounds over the whole corpus (20 for the renamer
corpus), best of two runs interleaved. All 367 units parse in every parser. Run-to-run spread
reached 15-30% on the shared machine, so ratios within about 20% are ties.

Census corpus, Bun 1.4.4, ms. "Walk" visits every node with the same JS walker. "Scope" adds
scope analysis: terser's `figure_out_scope`, eslint-scope 9.1.2 on acorn, yuku's `analyze`.

| parser              | parse | walk | scope |
| ------------------- | ----: | ---: | ----: |
| terser 5.51.2       |   601 |  717 |   935 |
| yuku 0.30.1         |    65 |  114 |   133 |
| meriyah 7.4.5       |   194 |  231 |       |
| oxc-parser 0.162.0  |   204 |  284 |       |
| acorn 8.19.0        |   223 |  261 |   446 |
| @babel/parser 8.1.5 |   261 |  341 |       |
| @swc/core 1.16.30   |   346 |  445 |       |
| @swc/wasm 1.16.22   |   531 |  579 |       |

- oxc-parser's raw transfer doesn't run on Bun: `rawTransferSupported()` returns false on any
  Bun, which can't allocate the 4 GiB ArrayBuffer it needs. On Node 22.23.5 it took 96 ms to
  parse against Node's 421 for terser and 61 for yuku.
- @swc/core and @swc/wasm reject `using` declarations unless `explicitResourceManagement` is
  set. Both ran slower than terser on Node (465 and 411 ms to parse).
- @swc-next/parser 0.10.1 was measured in a later run, beside a re-run of the leaders. There
  it parsed the census corpus in 64 ms on Bun (yuku 88, oxc-parser 267, meriyah 185,
  terser 639) and 50 ms on Node. It has no scope analysis, and 0.10.1 was published that day.

Parsing is a sliver of the renamer: `renameForBrotli` took 429 s across the 27 minified
scripts, and 0.6 s of that (0.14%) was its three terser parse + scope passes. Brotli scoring
is the rest. On the renamer corpus, yuku parsed and resolved scopes in 21 ms against
terser's 179.

The census is where a parser pays, so it moved to yuku in #1. On the pre-rename staged tree
(529 files, `CLASS_NAMES=off`) the yuku and terser censuses agreed on every field: 43,284
positions, 9,307 reserved words with the same first reasons, 1,300 renameable names, 35
prefixes, 21 tainted files, 32 misses. The census median over 6 runs fell from 3,350 to
2,375 ms. With yuku's native addon unlinked it fell back to its bundled WebAssembly, still
agreed on every field, and took 2.4-3.1 s.

The adapter's own checks: shifting template segments by one character moved 3,321 positions,
so the comparison catches a broken adapter. 22,419 of 22,420 defs matched terser's flags and
`orig`/`references` counts. The one that didn't is a terser quirk: in `async e=>`, terser
starts `e` at `async`. A second quirk splits the bindings of 5 of the 27 readable twins,
though of none of the minified scripts: terser starts a parenthesized node at its `(`, so
`(a).x` reports `a` one character early and the renamer would pin it. Minified code keeps no
parentheses around a bare name, so the renamer never meets it.
