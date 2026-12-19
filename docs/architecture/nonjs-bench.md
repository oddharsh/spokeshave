# Non-JS engine benchmark: method and tables

Speed and output bytes for the CSS, HTML, JSON, SVG and XML engines studied in
the sibling `css-*`, `html-*`, `json-*` and `xml-*` docs. Lessons drawn from
these numbers are in [nonjs-lessons.md](nonjs-lessons.md). Measured
2026-12-07.

## Setup

- Hardware: Mac15,10, Apple M3 Max, 14 cores (10 performance, 4 efficiency),
  36 GB. Rust 1.99.1 (`--release`, fat LTO, 1 codegen unit), Bun 1.4.6.
- **The machine was under load.** Other builds ran on the box throughout:
  load average 11.5 to 15.5 at every timing round (`uptime` before and after
  each round is listed below). Absolute times are probably inflated and the
  spreads wider than on a quiet machine. Rankings held across all 3 rounds.
  Byte results are unaffected.
- Corpus: `~/noodling/shave-corpus/corpus.json`, inputs from the site
  worktree's `.build/public`. CSS: the 9 readable twins (`*.src.css`), 131,923 B,
  each with the site's `custom-media.css` appended as `tools/lib/css-parse.ts`
  does (158,869 B as fed). HTML: 74 readable twins (`*.src.html`), 4,718,065 B.
  JSON: 226 files, 1,872,666 B. SVG: 13 files, 31,567 B. XML: 5 feeds and
  sitemaps, 41,380 B.
- Harness: `~/noodling/arch-study/bench-nonjs/` (outside both repos). Rust
  engines in `src/main.rs` (exact pins in `Cargo.toml`: lightningcss
  1.0.0-alpha.72, minify-html 0.18.1, html5ever 0.40.1 with markup5ever_rcdom,
  lol_html 3.0.3, serde_json 1.0.157 with `preserve_order`, simd-json 0.19.0,
  sonic-rs 0.5.12, quick-xml 0.42.0). JS-hosted engines in `js/bench.ts` (exact
  pins: lightningcss 1.33.0, esbuild 0.28.2, csso 5.0.5, svgo 4.1.0; the site's
  `tools/lib/html-minify.ts` imported from the site worktree; Bun's own JSON).
  Rerun with `./target/release/bench-nonjs <corpus> out 30` then
  `cd js && bun bench.ts <corpus> ../out 30`; `bun aggregate.ts runs` joins
  rounds.

## Method

- Warm and in-process: 3 discarded passes, then 30 timed passes. One pass runs
  the engine over every file of the kind; a row's time is the sum over files.
  The tables report the median pass, and MB/s is input bytes over that median.
- Per layer where the API separates them. Layers are timed inside the same
  pass with `Instant` / `Bun.nanoseconds()` around each call, so they add up
  to the `total` row. Where an engine fuses layers (minify-html, lol_html,
  Lightning from Node, esbuild) there's one row.
- 3 rounds, about 2 minutes apart. The tables give the median of the 3 round
  medians, each round's median, and the widest p10..p90 seen in any round.
- **Control.** Each side runs one row twice per pass ("CONTROL ... x2"). The
  timer has to report about 2x the plain row, or it can't see a 2x
  regression. It did: serde_json 10.73 vs 4.69 ms (2.29x), Bun JSON 5.15 vs
  2.81 ms (1.83x).
- Caveats per engine:
  - esbuild's `transformSync` runs the Go binary as a child process and talks
    to it over a pipe, so its time includes IPC **(unverified how much)**.
  - esbuild and csso don't resolve `@custom-media`: they keep the definitions
    and the `(--name)` queries, which no browser parses. They get the same
    sheets with custom media already resolved by Lightning at `minify: false`
    (82,892 B), so all three CSS engines emit the same semantics.
  - minify-html uses the site's old `HTML_MINIFY_CFG` (inline CSS and JS off),
    copied into `src/main.rs`. "minify-html+inline" turns `minify_css` and
    `minify_js` on, which runs its bundled Lightning and Oxc.
  - lol_html "rewrite" has no handlers; "+handlers" adds an `element!("*")`
    and a `text!("*")` handler, which forces full tokenization. Its output is
    asserted byte-identical to the input on all 74 pages.
  - simd-json parses in place, so each pass copies the input first; the copy
    is its own row.
  - quick-xml round-trips (read events, write them back) byte-identically on
    all 18 SVG and XML files; that's asserted. `quick-xml-trim` sets
    `trim_text(true)`, a crude minifier that isn't safe for SVG text in
    general.
  - svgo layers: `parseSvg`, then each of the 34 `preset-default` plugins
    called alone through `invokePlugins`, then `stringifySvg`. Calling plugins
    one at a time adds about 1 ms over `optimize()`, which is its own row.
  - XML feeds have no minifier in this set; svgo is SVG-only.

## Timings

Load at each round (from `uptime`):

```
js-1.txt: 10:56 load averages: 11.86 14.76 25.09
js-1.txt: 10:56 load averages: 14.47 15.20 25.07
js-2.txt: 10:58 load averages: 13.37 14.67 23.82
js-2.txt: 10:58 load averages: 15.54 15.10 23.86
js-3.txt: 11:00 load averages: 12.02 13.67 22.31
js-3.txt: 11:00 load averages: 13.86 14.02 22.34
rust-1.tsv: 10:56 load averages: 12.03 14.84 25.18
rust-1.tsv: 10:56 load averages: 11.86 14.76 25.09
rust-2.tsv: 10:58 load averages: 14.01 14.82 23.92
rust-2.tsv: 10:58 load averages: 13.37 14.67 23.82
rust-3.tsv: 11:00 load averages: 11.54 13.62 22.40
rust-3.tsv: 11:00 load averages: 12.02 13.67 22.31
```

| Kind | Engine                | Layer                | Median of round medians (ms) | Round medians (ms)  | Widest p10..p90 (ms) | MB/s  |
| ---- | --------------------- | -------------------- | ---------------------------- | ------------------- | -------------------- | ----- |
| css  | lightningcss-node     | total                | 1.933                        | 1.93, 1.76, 2.08    | 1.71..2.50           | 82    |
| css  | esbuild               | total                | 7.798                        | 8.49, 6.29, 7.80    | 5.75..13.26          | 11    |
| css  | csso                  | parse                | 2.115                        | 2.15, 2.02, 2.12    | 1.84..3.35           | 39    |
| css  | csso                  | compress             | 9.018                        | 8.98, 9.02, 9.30    | 7.71..11.43          | 9     |
| css  | csso                  | generate             | 1.218                        | 1.22, 1.20, 1.25    | 1.08..1.73           | 68    |
| css  | csso                  | total                | 12.317                       | 12.32, 12.17, 12.95 | 10.83..15.84         | 7     |
| html | site-html-minify      | total                | 28.733                       | 28.73, 28.04, 29.96 | 24.96..32.10         | 164   |
| json | bun-json              | parse                | 1.699                        | 1.70, 1.52, 1.97    | 1.40..2.40           | 1102  |
| json | bun-json              | stringify            | 1.027                        | 1.03, 0.91, 1.10    | 0.81..1.38           | 1823  |
| json | bun-json              | parse+stringify      | 2.814                        | 2.81, 2.43, 3.07    | 2.26..3.68           | 665   |
| json | CONTROL bun-json x2   | parse+stringify      | 5.147                        | 5.15, 4.60, 5.58    | 4.36..6.33           | 364   |
| svg  | svgo                  | parse                | 1.423                        | 1.42, 1.36, 1.46    | 0.98..1.60           | 22    |
| svg  | svgo                  | plugins(34 passes)   | 9.194                        | 9.19, 8.74, 9.68    | 7.89..10.66          | 3     |
| svg  | svgo                  | stringify            | 0.235                        | 0.23, 0.23, 0.25    | 0.19..0.31           | 134   |
| svg  | svgo                  | total                | 10.830                       | 10.83, 10.39, 11.46 | 9.35..12.43          | 3     |
| svg  | svgo optimize()       | total                | 9.842                        | 9.84, 8.55, 10.11   | 8.05..11.84          | 3     |
| css  | lightningcss-rs       | parse                | 1.313                        | 1.27, 1.40, 1.31    | 1.22..1.71           | 121   |
| css  | lightningcss-rs       | minify               | 0.475                        | 0.44, 0.52, 0.47    | 0.41..0.66           | 334   |
| css  | lightningcss-rs       | print                | 0.290                        | 0.27, 0.32, 0.29    | 0.26..0.42           | 548   |
| css  | lightningcss-rs       | total                | 2.081                        | 1.99, 2.27, 2.08    | 1.89..2.76           | 76    |
| html | minify-html           | total                | 31.796                       | 31.80, 31.72, 32.38 | 30.99..33.58         | 148   |
| html | minify-html+inline    | total                | 91.335                       | 90.85, 91.33, 93.88 | 86.55..99.66         | 52    |
| html | html5ever             | tokenize             | 22.567                       | 22.57, 22.42, 23.17 | 21.93..25.65         | 209   |
| html | html5ever             | tokenize+tree        | 31.627                       | 31.62, 31.63, 32.47 | 30.11..34.86         | 149   |
| html | html5ever             | serialize            | 2.931                        | 2.88, 2.93, 3.09    | 2.65..3.25           | 1610  |
| html | html5ever             | total                | 34.563                       | 34.49, 34.56, 35.64 | 32.76..37.86         | 137   |
| html | lol_html              | rewrite              | 2.230                        | 2.23, 2.23, 2.30    | 2.13..2.50           | 2116  |
| html | lol_html+handlers     | rewrite              | 10.926                       | 10.93, 10.45, 11.30 | 10.21..11.78         | 432   |
| json | serde_json            | validate(IgnoredAny) | 1.015                        | 1.01, 1.00, 1.04    | 0.98..1.08           | 1845  |
| json | serde_json            | parse(Value)         | 3.337                        | 3.34, 3.26, 3.46    | 3.20..3.61           | 561   |
| json | serde_json            | print                | 1.352                        | 1.35, 1.32, 1.38    | 1.28..1.47           | 1385  |
| json | serde_json            | parse+print          | 4.687                        | 4.69, 4.58, 4.82    | 4.50..5.00           | 400   |
| json | simd-json             | copy                 | 0.057                        | 0.06, 0.06, 0.06    | 0.04..0.11           | 32854 |
| json | simd-json             | parse(BorrowedValue) | 1.562                        | 1.55, 1.56, 1.66    | 1.48..1.72           | 1199  |
| json | simd-json             | print                | 1.143                        | 1.14, 1.14, 1.19    | 1.10..1.25           | 1638  |
| json | simd-json             | copy+parse+print     | 2.756                        | 2.75, 2.76, 2.91    | 2.63..3.02           | 679   |
| json | sonic-rs              | validate(IgnoredAny) | 0.978                        | 0.98, 0.97, 1.00    | 0.93..1.09           | 1915  |
| json | sonic-rs              | parse(Value)         | 0.648                        | 0.64, 0.65, 0.68    | 0.60..0.77           | 2890  |
| json | sonic-rs              | print                | 0.832                        | 0.83, 0.82, 0.88    | 0.79..0.96           | 2251  |
| json | sonic-rs              | parse+print          | 1.482                        | 1.48, 1.48, 1.55    | 1.39..1.71           | 1264  |
| json | CONTROL serde_json x2 | parse+print          | 10.733                       | 10.73, 10.51, 11.07 | 10.22..11.44         | 174   |
| svg  | quick-xml             | tokenize(events)     | 0.036                        | 0.04, 0.03, 0.04    | 0.03..0.04           | 877   |
| svg  | quick-xml             | tokenize+write       | 0.041                        | 0.04, 0.04, 0.04    | 0.04..0.07           | 770   |
| svg  | quick-xml-trim        | tokenize+trim+write  | 0.042                        | 0.04, 0.04, 0.04    | 0.04..0.05           | 752   |
| xml  | quick-xml             | tokenize(events)     | 0.049                        | 0.05, 0.05, 0.05    | 0.05..0.06           | 844   |
| xml  | quick-xml             | tokenize+write       | 0.067                        | 0.07, 0.07, 0.07    | 0.07..0.08           | 618   |
| xml  | quick-xml-trim        | tokenize+trim+write  | 0.072                        | 0.07, 0.07, 0.07    | 0.07..0.08           | 575   |

### svgo time by plugin

Share of the 34-pass transform time, summed over every timed pass (first
30-iteration run; later rounds kept the same order).

| Plugin                       | Share |
| ---------------------------- | ----- |
| removeHiddenElems            | 23.2% |
| removeUselessStrokeAndFill   | 13.3% |
| convertPathData              | 11.0% |
| minifyStyles                 | 10.3% |
| removeUnknownsAndDefaults    | 8.6%  |
| cleanupIds                   | 7.3%  |
| mergePaths                   | 3.7%  |
| cleanupNumericValues         | 3.4%  |
| everything else (26 plugins) | 19.2% |

## Output bytes

Raw bytes and brotli at quality 11 with `BROTLI_PARAM_SIZE_HINT` set to the
file size (Bun's `node:zlib`, text mode), each file compressed alone, summed
over the kind. "INPUT" is the readable source without the appended custom
media. "shipped" is the site's served minified twin (`*.css`, `*.html`), which
also carries the build's site-wide class and custom-property mangler and, for
HTML, Oxc and Lightning over inline blocks.

| Kind | Engine                                              | Raw       | Brotli 11 |
| ---- | --------------------------------------------------- | --------- | --------- |
| css  | INPUT                                               | 131,923   | 36,282    |
| css  | Lightning (Rust and Node, identical on 9/9)         | 71,030    | 16,554    |
| css  | esbuild                                             | 69,978    | 16,642    |
| css  | csso                                                | 69,004    | 16,476    |
| css  | shipped                                             | 64,098    | 15,827    |
| html | INPUT                                               | 4,718,065 | 1,086,178 |
| html | site html-minify.ts                                 | 4,427,000 | 1,061,875 |
| html | minify-html                                         | 4,426,982 | 1,061,888 |
| html | minify-html+inline                                  | 4,224,669 | 1,017,333 |
| html | shipped                                             | 3,846,751 | 923,646   |
| json | INPUT                                               | 1,872,666 | 490,420   |
| json | Bun, serde_json, sonic-rs (byte-identical to INPUT) | 1,872,666 | 490,420   |
| json | simd-json                                           | 1,872,666 | 501,552   |
| svg  | INPUT                                               | 31,567    | 8,779     |
| svg  | svgo                                                | 28,757    | 8,322     |
| svg  | quick-xml-trim                                      | 31,555    | 8,749     |
| xml  | INPUT                                               | 41,380    | 5,635     |
| xml  | quick-xml-trim                                      | 41,380    | 5,635     |

simd-json's brotli total moves between runs (501,638 in one run, 501,552 in
another) because its object order above 32 keys comes from a seeded hash
([json-simd-json.md](json-simd-json.md)).

### svgo byte ablation

Each `preset-default` plugin turned off alone; bytes added against the full
preset (28,757 raw, 8,322 brotli). A negative number means the output got
smaller with the plugin off. Plugins with no effect either way are left out.

| Plugin off                | Raw    | Brotli 11 |
| ------------------------- | ------ | --------- |
| cleanupIds                | +1,108 | +291      |
| removeUnknownsAndDefaults | +748   | +69       |
| convertPathData           | +318   | +41       |
| sortDefsChildren          | 0      | +24       |
| convertTransform          | +27    | +9        |
| collapseGroups            | +119   | +7        |
| removeDeprecatedAttrs     | +14    | -1        |
| convertColors             | +6     | -5        |
| sortAttrs                 | 0      | -6        |
| mergePaths                | +252   | -7        |
| convertShapeToPath        | +326   | -52       |

## Agreement checks

- Lightning from Rust and from Node: byte-identical on 9/9 stylesheets.
- Lightning vs shipped CSS: 0/9, as expected (the shipped files are mangled
  and carry a banner comment).
- minify-html vs the site's html-minify.ts: byte-identical on 73/74 pages. The
  74th is the `hidden="until-found"` page that motivated the replacement.
- JSON: every input already equals `JSON.stringify(JSON.parse(x))` (226/226).
  serde_json and sonic-rs match Bun byte for byte on 226/226. simd-json
  matches by value on 226 and by bytes on 216; the 10 others are the files
  with an object over 32 keys.

## Notes on reading the per-engine docs

The per-engine docs quote the first 30-iteration run, taken before the 3
rounds above. Those numbers sit within or near each row's round range (for
example minify-html 32.6 ms then, 31.7 to 32.4 ms across rounds).

## Frontier for CSS, SVG and XML, 2026-12-19

`bun tasks/frontier/frontier.ts` runs every rival over the corpus files, checks
each output with the same oracle shave's output has to pass, and freezes the
sizes in `tasks/frontier/frontier.json` (`--check` reruns it and fails on any
difference). `bun tasks/eval.ts` builds the driver, runs it twice, refuses to
score unless both runs write the same bytes, and scores each file against the
smallest passing rival. A file shave fails scores as its source.

| Kind | Files | Oracle | shave brotli | Frontier | Gap | Files behind | Unverified | Gap |
| ---- | ----: | -----: | -----------: | -------: | --: | -----------: | ---------: | --: |
| css  |     9 |    9/9 |       16,582 |   16,616 | -34 |            4 |     16,454 | 128 |
| svg  |    13 |  13/13 |        8,700 |    8,697 |   3 |            7 |      8,621 |  79 |
| xml  |     5 |    5/5 |        5,405 |    5,424 | -19 |            0 |      5,400 |   5 |

shave leads CSS and XML and trails svgo on SVG by 3 B. The rivals that came
closest are Lightning for CSS and minify-xml for SVG and XML; everything else
failed the oracle on most files:

- csso (5.0.5) passes 0 of 9 sheets with restructuring on and 4 of 9 with it
  off. It drops `@media (width<=520px)` from lwe-base.css and prose.css.
- esbuild (0.28.2) passes 1 of 9 even with a 2024 browser target, because it
  rounds `oklch()` colors to hex (`oklch(46% .02 145)` to `#515b51`).
- svgo (4.1.0) passes 0 of 13 with its defaults, which rename ids that pages
  link to (`icons.svg#name`) and drop bimi.svg's `version`. With those
  plugins off it passes 5 of 13. 3 more fail because it drops a closing `Z`,
  which only draws the same when nothing strokes the path; the rest merge or
  drop groups and their `transform`.
- minify-xml (4.5.2) drops the `xmlns:atom` declaration from feeds that use
  `atom:link`; it passes 5 of 5 with namespace rewriting off.

"Unverified" is the smallest output from Lightning, minify-xml and the `-safe`
variants whether or not the oracle passed it. It bounds what a stronger oracle
could open: most of the CSS gap is csso output that also includes real bugs.

The path oracle compares the shape a `d` draws: every segment in absolute long
form (H and V as L, S and T with the reflected control point spelled out),
summed as exact decimals so a rounded coordinate still fails. Before it, the
oracle compared commands as written and passed 0 of svgo's icons, and SVG
read as a 1 B lead. `conformance/path-oracle.test.ts` pins the cases; 4
planted bugs in `shape()` (no reflection, float sums, `Z` leaving the pen,
arc radii treated as offsets) each fail 1 of its 6 tests.

### Shortest path spelling, 2026-12-19

`shave_xml_minifier`'s `path.rs` used to keep each command as written. It now
reads every segment into absolute coordinates with exact decimal sums and
writes the shortest spelling: absolute or relative, H or V where a coordinate
stays, S or T where the control point is the reflected one, with ties kept as
written. A coordinate past 18 fraction digits keeps the path as written.

| Step                                                       | SVG raw | SVG brotli | Gap to frontier | Files behind |
| ---------------------------------------------------------- | ------: | ---------: | --------------: | -----------: |
| before                                                     |  31,551 |      8,722 |              25 |            6 |
| shortest spelling (kept)                                   |  31,307 |      8,700 |               3 |            7 |
| plus a 1-character cost on changing the command (not kept) |         |      8,697 |               0 |            5 |

The kept step saves 22 B brotli, nearly all on `icons.svg` (-22) and
pixel-peeper.svg (-6); 5 icons grow 1 to 3 B, the size brotli 11 moves on any
small edit. The variant's 3 B is inside that same range, and SVG has no
held-out set to settle it, so it stays out.

`bun tasks/path-fuzz.ts 10000 <seed>` writes random paths as SVG files, runs
the driver, and checks each with the path oracle: 0 of 30,000 differ on seeds
1 to 3. Of 4 planted bugs, 3 fail the fuzz (relative from the subpath start:
1,553 of 3,000; H on an equal x: 779; Z leaving the pen: 51). The 4th, a wrong
reflection, is used the same way reading and writing S, so it cancels and only
loses bytes: the fuzz saves 40,617 B against 49,959 B, and `cargo test`'s
`shortest_spelling` fails.

Control: a planted bug in `shave_xml_minifier` that skips every `version`
attribute took the oracle column to 12/13 for SVG and 2/5 for XML, and the XML
gap from -19 to 0 B.
