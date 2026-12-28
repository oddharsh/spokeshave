# Dictionary-aware asset experiment

A dictionary update depends on two byte strings. A new name that saves a
byte in a cold script can invalidate long matches in every page that refers
to its URL. On site 93f9ec808, changing the Zstandard frame alone to omit
the optional content size won 161 of 1,285 comparisons with the earlier
Shave outputs. The same change won all 1,285 on the original target bytes.

## Picking the representation

Preserve the dictionary-sensitive layout for this snapshot. All 77 pages
and the hashed JS, CSS and SVG targets decompress to exactly the bytes of
the reference site. Keep the same dictionary snapshots and family choice.

- Use the site's existing JS and CSS results for identical inputs. Train
  these once with the site's normal validated transforms. The local
  adapter uses tasks/frozen.ts keyed by source plus configuration,
  including the JS pick and versions or stylesheet name, custom media and
  CSS transform. Only reuse trusted local artifacts. Callers must include
  all relevant versions and settings. On changed input the first build
  still pays the original transform cost. The experiment keeps the original
  icon sprite. It requires no JS source edits.
- Run native Shave over 280 staged inputs, including HTML after the site's
  inline transforms, static data and non-shell SVG. Keep default HTML
  printing. Validate the intermediate bytes before use and rebuild the
  hashes and generated files through the normal site pipeline.
- Search the cold and dictionary encoders offline. Accept only decoded
  streams that exactly match their target. The two caches are independent.
  This is an experiment with repeat builds of known inputs. It does not
  establish that native JS and CSS output alone can match these deltas.

## Training

Use a normal reference site in SITE and a separate candidate public tree.
Build the release site and encode examples first as in site-assets.md.
The coverage manifest lists logical names and kinds for the six native
languages, including assets whose output was frozen. The native replay
manifest contains only the inputs actually passed to the Rust driver.

```sh
export SITE=/path/to/reference/site
bun tasks/price.ts
bun tasks/twins.ts coverage.json "$public" "$br" train --all --price
bun tasks/deltas.ts "$public" "$delta" train
```

Use fresh cache directories. The extra Brotli trainer compiles a temporary
copy of the locked Rust encoder offline. It scales estimated literal
prices in the second parsing pass, then measures actual output. Neither
the registry nor the normal encoder is edited. This experiment depends
on the internals of brotli 9.1.5. Review the source change before an upgrade.

The delta trainer searches levels, match lengths and strategies with
the same raw dictionary. It keeps the original frame if smaller. The
cache key covers both full SHA-256 digests. Use cachedDelta before the
site's Zstandard batch, run the normal encoder for misses, then let the
site frame every result. The existing RFC 9842 header, Available-Dictionary
tag, response bytes and URL stay intact. Include a cache version in any
outer build memoization. Rerun training on source or dictionary changes.

After rebuilding, verify both sets together.

```sh
bun tasks/twins.ts coverage.json "$public" "$br" check --all
bun tasks/deltas.ts "$public" "$delta" check
```

The delta checker resolves the shell target by stem and extension, and
the dictionary by its full digest. It checks the site's envelope and
decompresses the reference and candidate with that dictionary. Every
reference path is required. Any tie or loss fails. Columns are group,
reference file, candidate file, reference bytes, candidate bytes and savings.
The cold check also reports five modeled rows without reference twins.

## Measured result

| Path        |    Wins | Site bytes | Paired bytes |  Saved |
| ----------- | ------: | ---------: | -----------: | -----: |
| Page DCZ    | 778/778 |  1,564,961 |    1,560,513 |  4,448 |
| Shell DCZ   | 507/507 |    650,116 |      648,097 |  2,019 |
| Cold Brotli | 473/473 |  2,906,817 |    2,889,479 | 17,338 |

The comparison includes DCZ headers. Both builds had identical sets of
delta filenames. The cold total fell another 1,479 bytes relative to the
earlier experiment, though 71 individual paths were larger than that
experiment. All stayed below the site baseline. These totals are inventory
sizes. A request receives one representation.

After one warmup per configuration, six alternating runs each gave
median wall times of 3.658 s for the original site, 3.173 s for the
previous Shave experiment and 3.104 s for paired replay. These include the
native process, output writes, site build and verification of cache hits.
BUILD_CACHE=0 disabled the site's ordinary cache. Both Shave experiments
used previously trained picks and Brotli streams. Paired replay additionally
used trained delta frames and frozen JS and CSS. The timer excludes offline
training, generating staged input snapshots and the separate comparison
commands. The small difference between the two Shave runs may be noise.

## Native standalone scripts and styles

A second experiment on the same site commit replaces all 41 frozen
transforms. The build runs the Rust driver on 321 staged inputs. The site
still handles inline blocks, bundling, the icon sprite, class census, final
hashes and generated files. The isolated copy expresses the block functions
in lens-tools and notepad as const function expressions because the JS
dialect rejects ambiguous block declarations. The JS oracle compares the
result against the original unedited scripts.

- Run `SITE=... bun tasks/pick-styles.ts inputs.json styles.json` after
  building the release site example. The trainer uses the site CSS oracle
  as an offline target. It proposes declaration moves, then requires a
  byte-identical second native print. The pick stores a source fingerprint
  and numeric positions. The Rust printer uses the site's token conventions
  and rejects stale plans, unknown properties and unsafe crossings.
- At the class planning step, pass the current census, default plan, prior
  class map and tooling exclusions to `stableClasses`. Recheck every name
  against the current census and retain the site's second census proof.
  This kept all nine served CSS hashes stable. Without stable names five
  hashes changed even with identical CSS coming out of the minifier.
- Build the site with these picks. With the release train_js example built,
  run `SITE=... bun tasks/js/dictionary.ts styles.json native-public next.json`.
  Old JS dictionaries vote on one-byte identifiers around matching contexts.
  The trainer uses native symbol lifetimes, then runs the native allocation
  verifier. Its projected Brotli and Zstandard sizes are scoring hints.
  Rebuild the entire site from source with next.json, including refreshing
  page inputs after hashing. Train and check both encoders as above.

| Built inventory | Smaller | Tied | Larger | Bytes saved |
| --------------- | ------: | ---: | -----: | ----------: |
| Brotli          |     473 |    0 |      0 |      17,507 |
| Page DCZ        |     634 |   48 |     96 |       2,904 |
| Asset DCZ       |     278 |    3 |    226 |     -82,720 |

All 1,285 original dictionary pairs are accounted for by logical path and
full dictionary digest. There were 27 additional asset deltas (31,086 B)
with no original pair. The strict delta check fails. The class allocation
alone raised the paired win count from 648 to 909. Training JS names brought
it to 912. Changing only the nav URL in the 44,497-byte about.html from
62e0f189 to 004267e1 grew its update against dictionary 92f738ec092698b3
from 65 to 74 bytes. Nav embeds other script URLs, so matching its hash by
reproducing the bytes also requires its dependencies to match.

After one warmup, four runs per configuration with alternating order gave
3.520 s stock, 2.999 s paired and 2.940 s native medians. As above, both
Shave builds used trained compression streams and BUILD_CACHE=0. Native
included reading and printing the 321 inputs each run. The 59 ms difference
between Shave builds is too small to establish a further speedup. These
results do not measure a cold encoder search or an entirely Rust site build.

## Eight-pass JavaScript search

On site 93f9ec808, the new plans change three scripts relative to
265af9a. Lens gained eight dictionary wins and Nav Tray gained eight.
The navigation importer changed too. Eight pages stopped winning,
including five updates for Garage Iroh. The selected combination
improves the total number of wins and saves bytes on both pages and
assets in aggregate against stock.

The offline Brotli price encoder now offers an eight-pass parse.
It re-estimates costs from the previous commands. The binding screen
and final JS encoder both try literal multipliers 1.05 and 1.11.
On the selected Lens output the two-pass and eight-pass encodes
at 1.11 took 12,483 and 12,464 bytes respectively. The stock budget
was 12,472 bytes. Rebuild the helper with `bun tasks/price.ts`
before training. Native printing and repeat builds do no extra passes.

| Built inventory | Smaller | Tied | Larger | Bytes saved |
| --------------- | ------: | ---: | -----: | ----------: |
| Brotli          |     473 |    0 |      0 |      17,974 |
| Page DCZ        |     687 |    9 |     82 |       8,706 |
| Asset DCZ       |     438 |    0 |     69 |       4,163 |

The strict delta check still exits 1 with 1,125 wins in 1,285 pairs.
The matched updates save 12,869 bytes in total. A further 27 updates
totaling 27,212 bytes have no counterpart. Five modeled files without
stock Brotli streams are excluded. The run resumed training from
verified compression frames for unchanged inputs. No portfolio
minifier outputs were reused. A fresh search can find different
streams for those unchanged inputs.

One warmup followed by six rotating runs per build gave medians of
3.795 s stock, 3.191 s with the previous native configuration and
3.056 s with the new one. New runs ranged from 2.943 to 4.310 s.
Both native timings include printing and the site build with
BUILD_CACHE=0 and trained compression streams. The search and both
offline training runs are excluded.

## Page-aware naming

Start with the 4091986 choices for site 93f9ec808. A one-byte name
change in nav.js affects the URL embedded in 74 page inputs. The
offline experiment screened native scope-compatible replacements for
single-letter bindings with one to six occurrences. It sampled one
miss per distinct reference size between 81 and 150 bytes. Among
promising candidates that still beat the script's Brotli target, it
compared page frames against 377 per-page dictionaries with reference
sizes above 80 bytes and previous margins of four bytes or less.

The selected plan changed binding 60 (zero-based) from f to p. Native
replay validates the assignment and the site computes the actual URLs.
The screen is a heuristic. Reproduce the selection with the checked-in
plan and matching inputs, then train both Zstandard encoders as below.
The staged HTML search also tries Brotli literal prices 1.2, 0.975 and
1.025. These saved another 230 bytes over 28 pages in this run.

| Built inventory | Smaller | Tied | Larger | Bytes saved |
| --------------- | ------: | ---: | -----: | ----------: |
| Brotli          |     473 |    0 |      0 |      17,830 |
| Page DCZ        |     695 |    1 |     82 |       9,064 |
| Asset DCZ       |     422 |    0 |     85 |     -14,786 |

The delta check still exits 1. Relative to 4091986 with Bun alone,
16 updates became strict wins and three stopped winning. Garage
Controls and Tooltips each lost by two bytes and Round Trip tied.
There are 1,117 wins across 1,285 paired updates and a net overhead
of 5,722 bytes. Another 27 updates totaling 27,543 bytes have no
baseline. Five modeled files have no stock Brotli stream. The new
plan with only Bun won 1,112 pairs. The old plan with both encoders
won 1,111. No cached portfolio output enters either native replay.

One warmup followed by six rotating runs per build gave medians of
7.339 s stock, 5.899 s with the previous native configuration and
5.947 s with the new one. New runs ranged from 5.385 to 7.242 s.
Both native timings include printing and the site build with
BUILD_CACHE=0 and trained compression streams. The search and both
offline training runs are excluded.

## Resuming an offline search

When comparing native plans on the same site snapshot, use a separate
output directory and pass the previous compression directory after
`resume`. For example, from the new replay site:

```sh
bun "$SHAVE/tasks/twins.ts" .replay/coverage.json .build/public .replay/br resume "$PREVIOUS/br" --all --price
bun "$SHAVE/tasks/deltas.ts" .build/public .replay/bun-delta resume "$PREVIOUS/bun-delta"
node "$SHAVE/tasks/deltas.ts" .build/public .replay/node-delta resume "$PREVIOUS/node-delta"
```

The same check and combine commands apply. Resume only reuses a verified
compressed stream for identical target bytes and, for DCZ, the identical
dictionary. A missing or larger stream triggers normal search. Invalid
streams fail verification. The prior directory contains no JS or CSS
compiler outputs. Use fresh training when changing encoder settings,
versions or reference budgets, since a previously valid stream may no
longer be the best choice. Use a separate prior directory for each
encoder to keep their searches independent.

## Independent Zstandard training

The Bun and Node versions of node:zlib can choose different parses of
the same bytes. To evaluate both, start with one isolated native build,
use fresh directories and run the following from the replay site.
SITE points at the stock site and SHAVE at the compiler checkout.

```sh
bun "$SHAVE/tasks/deltas.ts" .build/public .replay/bun-delta train
node "$SHAVE/tasks/deltas.ts" .build/public .replay/node-delta train
bun "$SHAVE/tasks/deltas.ts" .build/public .replay/delta combine .replay/bun-delta .replay/node-delta
BUILD_CACHE=0 bun run build
bun "$SHAVE/tasks/deltas.ts" .build/public .replay/delta check
```

Each delta invocation reports nonzero on any remaining tie or loss.
Check for both group totals and 1,285 rows before continuing. The two
training runs can proceed in parallel. Combine verifies the built
frame and each candidate against the full dictionary and target,
retains the shortest and keeps the first on equal lengths. A missing
or invalid frame is an error. Node is only used offline. It must support
native TypeScript and Zstandard dictionaries.

With the 4091986 native choices on site 93f9ec808, Bun's Zstandard
1.5.7 and Node's 1.6.0 together won 1,111 comparisons, up seven.
Matched overhead fell from 14,205 to 5,835 bytes. Neither the target
bytes nor the cold streams changed in that comparison.

## Joint importer search

The Nav Pipes and Infotip changes both alter the URL of nav.js.
A per-file decision loses this interaction. On a sample of 313 page
updates the previous plans won 217 comparisons. Changing Nav Pipes
alone won 204, changing Infotip alone won 196, and changing both won 234.

Run the offline ranker from the Shave root with two native public
trees from the same source revision and an earlier delta report.
Use the headerless stdout of tasks/deltas.ts for PRIOR_REPORT.

```sh
SITE="$SITE" bun tasks/js/importers.ts "$PRIOR_PUBLIC" "$TRIAL_PUBLIC" \
  "$PRIOR_REPORT" nav.js nav-pipes.js infotip.js
```

The ranker tests every subset of up to six direct imports. It uses the
site's own hash function and scores projected page URLs against the
decoded per-page dictionaries. It samples previous misses and wins of
at most three bytes, skipping reference frames of 80 bytes or less.
Those tiny frames mostly encode a single deletion. Three Zstandard
match lengths keep ranking inexpensive. This is a heuristic for one
importer, so the trial must keep the parent code and unrelated imports
stable. Never serve projected bytes. Rebuild the selected plans and
measure every actual output, including the omitted pages, family
dictionaries, asset frames and cold Brotli streams.

Only the two native binding plans changed relative to cf62850. The
projected parent matched the rebuilt nav.js byte for byte. This run
preserved all 411 previous asset wins, won another ten assets, gained
20 pages and lost ten pages. The strict check exits 1 with 1,104 wins,
nine ties and 172 larger updates. Matched updates cost 14,205 bytes
more than stock. Another 27 updates totaling 27,544 bytes have no
baseline. Five modeled files are excluded from the cold comparison.

| Built inventory | Smaller | Tied | Larger | Bytes saved |
| --------------- | ------: | ---: | -----: | ----------: |
| Brotli          |     473 |    0 |      0 |      17,721 |
| Page DCZ        |     683 |    9 |     86 |       3,646 |
| Asset DCZ       |     421 |    0 |     86 |     -17,851 |

After a warmup and six rotating runs per configuration, median wall
times were 10.454 s stock, 9.715 s for the previous native choices and
8.692 s using the joint choices. Both native runs include printing
and use trained compression streams with BUILD_CACHE=0. Training
and importer ranking happen offline and are excluded.

## Direct dictionary search

For site 93f9ec808 the offline JS trainer now tries single-letter changes
and swaps between overlapping bindings. It scores actual Zstandard frames
against a missed dictionary and the best current margin. It samples the
nearest, middle and largest misses and makes at most two passes per sample.
The native compiler checks the selected allocation. The optional
`literal_first` layout reverses equality with an inert string, number,
null or unbound global undefined on the right. It leaves relational
operators and shadowed undefined alone.

The cold search also tries a 1.15 Brotli price multiplier. On exact
Zstandard ties the encoder tries skipping up to eight leading bytes of
raw history. Distances from the end still match. Decoding always uses
the full advertised dictionary. Formatted dictionaries are excluded
from this search.

The measured manifest combines individually trained choices after
rebuilding importers and pages. Running the JS trainer alone does not
reproduce this selection. It contains no cached portfolio outputs.
The same isolated site adapter handles inline transforms, two block
function rewrites, class allocation and asset hashing as before.

| Built inventory | Smaller | Tied | Larger | Bytes saved |
| --------------- | ------: | ---: | -----: | ----------: |
| Brotli          |     473 |    0 |      0 |      17,668 |
| Page DCZ        |     673 |   24 |     81 |       3,390 |
| Asset DCZ       |     411 |    0 |     96 |     -18,506 |

Against 2b5e118, all 348 previous asset wins survived and 63 more
won. Six pages started winning and 23 stopped. The strict delta check
still exits 1 with 1,084 wins in 1,285 matched updates and 15,116 bytes
of net overhead. Another 27 updates totaling 27,206 bytes have no
baseline. Five modeled files have no reference Brotli representation.

After one warmup and six rotating runs per configuration, median
wall times were 7.770 s stock, 7.201 s with the 2b5e118 picks and
6.670 s with the new picks. Both native runs use the same release
printer and include the build with BUILD_CACHE=0 and trained compression
frames. Offline training is excluded. The new range was 6.211 to
8.298 s. All three builds slowed late in the run, so compare within
this session and avoid extrapolating a precise speedup.

## Native layout search

On the same site snapshot, the next search also tries hoisted functions
after the directive prologue and plain string expressions as templates.
Both choices are opt-in. Static module names, property keys, directives,
backslashes, backticks and interpolation markers keep their syntax. Nested
inputs such as lwe/ask.js are matched to hashed assets by basename, then
to updates by full dictionary digest.

Run the dictionary trainer above with the release price encoder installed.
It ranks candidates by the number of reference frames beaten, then tries
more encoder settings on the shortlist. A candidate just over the cold
budget can change infrequently used names within the native scope
constraints. Run the full build after selecting plans. Only the resulting
asset hashes give the final scores for importers. The recorded run also
tried individual combinations of file plans and retained the measured
manifest. Use empty compression directories when retraining. The expanded
Zstandard search spends additional offline time on near misses.

| Built inventory | Smaller | Tied | Larger | Bytes saved |
| --------------- | ------: | ---: | -----: | ----------: |
| Brotli          |     473 |    0 |      0 |      17,342 |
| Page DCZ        |     690 |   10 |     78 |       3,524 |
| Asset DCZ       |     348 |    0 |    159 |     -39,757 |

Relative to 420b922, 150 updates became wins and 24 stopped winning
(16 Lens Boot, seven Ask and one page). The delta check still exits 1.
Across matched pairs the remaining overhead is 36,233 bytes. A further
27 new updates totaling 27,566 bytes have no reference counterpart. The
cold total is 165 bytes above 420b922. The 473-file comparison excludes
the same five modeled representations as before.

In six timed runs per configuration after a warmup, the median stock
build took 4.109 s, native 420b922 took 3.565 s and the layout search
picks took 3.385 s. These are same-session medians with BUILD_CACHE=0,
including native printing and previously trained compression streams.
They exclude training. The new runs ranged from 3.305 to 5.262 s.
The build directories were also used for a local browser check during
warmup and early timing, so small differences should be treated as noise.
