# Replay Brotli picks in shave

The ordinary driver runs no compression search. The optional search tries
16 allocations of one-letter JS names and four HTML variants per file.
It scores the real output with Brotli quality 11 and the input size hint.
A tie keeps the earlier candidate, starting with the default. A JS shuffle
only exchanges names already assigned to distinct slots after exclusions.
Every winning shuffle must also pass the independent alpha-equivalence check.

Sorting HTML attributes by name keeps repeated prefixes together when one
value starts needing quotes. The other choice lets the parser infer head and
body start tags. These choices can change the serialized text. Run the DOM
check on the replay and verify readers that inspect raw HTML separately.

## Run

Use a built site and a fresh output directory. The manifest points to local
files. Rerun the search after changing inputs or the driver. A pick is an
optimization hint, with no freshness guarantee.

```sh
export SITE=/path/to/site
out=$(mktemp -d)
bun tasks/corpus.ts > "$out/corpus.json"
bun tasks/pick.ts "$out/corpus.json" "$out/picks.json"
target/release/examples/site "$out/picks.json" "$out/replay"
HTML_ORACLE=dom bun tasks/oracle.ts "$out/corpus.json" "$out/replay"
```

Check the pass counts. The oracle reports mismatches on stdout. The search
fails on driver refusals. At site revision `93f9ec808`, two classic scripts
need source changes before running the full pipeline. In temporary copies
we replaced the block declarations of `addRow` in lens-tools.ts and
`outside(e)` in notepad.ts with block-local const function expressions.
Both are used only after initialization in that block. The refusal protects
against Annex B hoisting. Keep it enabled.

## Measurements

Against spokeshave `833ad81`, both drivers used the same 363 inputs with
the two edits above. Each file counted once. The base column measures the
old driver, the default column includes updated site HTML rules, and the
last column replays the picks.

| Kind  | Files | Base q11 | Default q11 | Replay q11 |
| ----- | ----: | -------: | ----------: | ---------: |
| JS    |    32 |   100949 |      100949 |     100873 |
| HTML  |    77 |  1012306 |     1012227 |    1011044 |
| CSS   |     9 |    16798 |       16798 |      16798 |
| JSON  |   227 |   509510 |      509510 |     509510 |
| SVG   |    13 |     8722 |        8722 |       8722 |
| XML   |     5 |     5677 |        5677 |       5677 |
| Total |   363 |  1653962 |     1653883 |    1652624 |

No file grew against base. Chrome parsed 68 changed pages to identical
trees and nine more matched by bytes. The VM oracle accepted the 32 JS
outputs against the original site inputs, but stubs exercise limited paths.
The site's committed JS pipelines before binding renames still beat this
replay by 284 B. The totals exclude subsequent cross-file renames, inline
processing, response headers and shared dictionary compression.

On a busy 14-thread Mac, two warmup pairs followed by 20 alternating pairs
gave median paired reductions of 14% in driver wall time and 17% in process
user CPU. Replay won 14 wall pairs and all 20 CPU pairs. Wall time covers
reading through minification and excludes writing results. CPU includes
writing. Neither includes the offline search. CSS timing was mixed and
should be treated as a tie. Remeasure on an idle host before setting budgets.

## Deeper JavaScript search

Use the same built site, adjusted corpus and absolute SITE path as above.
The site supplies the reference CSS reservations. Its planner sees prefix
decrements such as `--a` as custom properties, so changing one can shift
unrelated CSS names. Training checks those tokens against the site's JS
portfolio and tries another seed when necessary.

```sh
bun tasks/pick.ts "$out/corpus.json" "$out/deep.json" --deep-js
target/release/examples/site "$out/deep.json" "$out/deep"
```

The trainer keeps the best compatible seed in contention. It scores 32
combinations of declaration order, function inlining, exit wrapping,
const retention and guard compaction. It tunes local names on a shortlist
and tries two wider rounds on the leader. Each replacement must pass the
VM comparison and replay byte for byte. The ordinary Rust driver compresses
once and checks the saved allocation against live scopes, pinned names and
globals. An FNV-1a source fingerprint catches stale inputs. It provides no
authentication. Regenerate picks when the source, toolchain or site changes.

For a second pass, build a temporary copy of the site with the first
replay's scripts in place of the JS portfolio output before banners, import
hashes and CSS rewrites. Pass that build's public directory to the trainer.
It checks the binding order and tries renames scored on those built bytes.
Rebuild and measure again because import hashes can change.

```sh
bun tasks/pick.ts "$out/corpus.json" "$out/refined.json" --deep-js "$prior_public"
target/release/examples/site "$out/refined.json" "$out/refined"
```

This integration is experimental. The site still needs a build adapter
and the two source edits above. Updating the site's spokeshave dependency
also changes the digest of src/rename.ts, so refresh the site's stored
rename maps when adopting it.

### Results on the same 32 scripts

| Stage                       | Site q11 | Refined shave q11 | Saved |
| --------------------------- | -------: | ----------------: | ----: |
| Before site binding renames |   100589 |             99828 |   761 |
| After site binding renames  |    99902 |             99828 |    74 |
| Built .js.br files          |   101656 |            101550 |   106 |

The first two rows use the same shave output. The last counts each built
script once without traffic weighting or dictionary compression. 21 shrank,
one tied and ten grew. The biggest changes were lens.js (53 B smaller)
and nav-pipes.js (64 B larger). All 32 passed the VM comparison against
original inputs. Eight browser visits matched across 146 readings with
class names enabled. Both builds returned 503 for the Lens browser backend,
so its successful response path remains untested.

The refinement search took 62 seconds offline. Over 40 alternating pairs
after two warmups on the 363 inputs, median driver wall times were 34.19 ms
for seed replay and 33.90 ms for refined replay. Treat wall time as a tie.
Median paired user CPU fell 4.7% and improved in 38 pairs. These timings
exclude search and the surrounding site build.
