# Measuring final site assets

The comparison uses the built site at 93f9ec808 and an isolated build with
Shave picks. Each path counts once, even when two paths share the same bytes.
The 363 native inputs cover six languages. 358 have Brotli files. Another
115 Brotli paths include Markdown, readable HTML, plain text, copies of
hashed assets, a dictionary and WebAssembly. The encoder takes the final
bytes of these paths as given. It never rewrites Markdown or WebAssembly.

| Experiment                                    | Smaller | Equal | Larger | Total bytes |
| --------------------------------------------- | ------: | ----: | -----: | ----------: |
| Site build                                    |         |       |        |   2,906,817 |
| Shave build with the same Brotli q11 settings |     179 |   268 |     26 |   2,904,293 |
| Encoder search on original site bytes         |     446 |    27 |      0 |   2,892,809 |
| Shave build with encoder search               |     473 |     0 |      0 |   2,890,958 |

Each row compares with the first row. 103 wins are one byte. Five other
files lack a baseline Brotli stream and are excluded from this table.
Encoding them locally saved 114 bytes in total. A new build can invalidate
any of these results.

## Replay and training

Build the native driver and the alternate offline encoder.

```sh
cargo build --release -p shave --example site --example encode
target/release/examples/site picks.json out
SITE="$site" HTML_ORACLE=dom bun tasks/oracle.ts picks.json out
```

Use a manifest of staged inputs. The experiment uses the site's own inline
JS and CSS transforms before HTML, and the JS experiment's block function
rewrites in lens-tools and notepad. Run the JS oracle against the original
scripts. The site still owns class renaming, banners, CSP and hashed URLs.
The local experiment fed replay outputs into a separate copy of the build
at those stages. This repository does not install the site adapter.

Picks are per input. Keep them with the exact snapshot they were trained
on. Re-run the oracles on every change. The numeric indices are zero based.

- CSS moves are triples of final declaration block, source and destination.
  The experiment tried moving declarations later in each block in two
  greedy passes, scoring the final names. Replay checks each crossed
  property against an allowlist and rejects conflicts. Order is observable
  through CSSOM. Use only for rules whose declaration order is unobserved.
- JSON moves are triples of object depth, key and destination. Only opt in
  for records read by key. The search permuted four histogram channels
  and tried moving cm in per-photo records, date inside metadata records
  and meta in the resume. Never reorder the outer photo index.
- SVG attribute order uses a stable seeded rank. Only the icon sprite
  needed it. Check both XML semantics and any consumers of serialized text.
- For HTML keep the original attribute order. On remaining misses run
  `bun tasks/pick-pages.ts after-inline.json picks.json page.html ...`.
  The picker scores quotes with the deploy banner. Final hash rewrites
  can change the winner, so always measure the resulting build.

Given the baseline site and a separate candidate public directory, train
into a fresh cache. Then use `cachedTwin(cache, bytes)` from
`tasks/brotli-cache.ts` at the site's final compression boundary. A miss
returns undefined so the normal encoder can run. A corrupt stream fails.
Include the trained cache version in the site's outer build cache key.

```sh
SITE="$site" bun tasks/twins.ts picks.json "$public" "$cache" train --all
# Rebuild with the trained cache, then verify the actual streams.
SITE="$site" bun tasks/twins.ts picks.json "$public" "$cache" check --all
SITE="$site" bun tasks/twins.ts picks.json "$public" "$cache" q11 --all
```

The last command is a diagnostic control that recompresses both sides
with identical settings. Each mode exits nonzero on any tie or loss.
Without `--all` the comparison covers only the manifest. The output lists
baseline path, baseline size, built size, selected size and signed delta.
A modeled row uses q11 as its missing baseline. Check mode requires
byte-for-byte equality between each built twin and its cached stream.
Cache keys use SHA-256 of final raw bytes. Keep the cache local. A stream
contains the entire asset.

## Timing and limits

Across 100 alternating pairs after two warmups, native median wall time
was 34.50 ms at f47a38e and 34.37 ms here. The median paired ratio was
1.003. A separate run under load gave 1.023. Treat the difference as
noise. The driver timer excludes file writes and encoder training.
Cold encoder training from raw final bytes took 10.3 seconds and reproduced
all 474 distinct streams. Reading and decoding the 473 built paths from a
warm cache took 36 ms median over 20 runs with raw inputs in memory.
These are separate measurements. End-to-end build parity is unproven.

Cold Brotli size is only one delivery path. Against the existing page
dictionaries the same 778 DCZ deltas grew from 1,564,961 to 1,642,956
bytes. Shell deltas changed from 507 files totaling 650,116 bytes to 543
totaling 823,653 bytes. Inventory totals do not measure actual traffic.
Measure dictionary reuse and request weights before adopting these picks.
