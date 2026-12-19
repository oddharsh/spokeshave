# Per-file picks: measured and declined

A pick is a choice the minifier makes for one file, found by an offline
search and replayed by the driver. PR 25 (`0308167`, `0454e56`) searched
naming seeds, stored name allocations, compressor choices and HTML
attribute order, but it searched held-out files and scored every pick on
the file it was searched on. This record rebuilds the JS compressor picks
on main `aaa7221` with the held-out set left alone, and declines them.

## Rules the evaluation kept

Searching each file the site ships is fair, because the site's build could
run the same search on every file. Three things aren't: reading held-out
scripts during development, tuning the search on held-out, and keeping
held-out picks. So the search procedure was fixed on tuned and study, run
once on held-out, and only held-out's sum was read. Picks were written for
tuned files only.

The keep rule: a change ships only if it helps at least 2 of the 3 sets
and hurts none, past noise. Sizes are climb.ts's model (brotli q11 after
renameForBrotli from 16 starting namings, mean over 64 permutations), with
the baseline saved at main `aaa7221` under Bun 1.5.0+9749a871a.

## What the search does

`compress::Choices` has 4 switches, each turning off a pass that saves bytes
over the corpus but can cost brotli on one file: moving function
declarations to the end of a body, inlining a function called once,
wrapping the statements after an early exit, and respelling `const` as
`let`. A variant numbers the 16 combinations; 0 is the default.

`tasks/js/pick.ts` minifies each script under every variant, renames each
distinct output from 4 shuffled starts with seeds 1000 to 1003 (climb.ts
uses 0 to 15, so search luck doesn't carry into the judgment), and keeps
the variant with the lowest mean. The winner must pass the vm oracle.
Seven tuned scripts that the driver loads as modules but climb.ts parses as
scripts keep the default, since the driver would replay a variant nobody
measured.

## Results

Tuning on tuned and study, 6 settings. "Variants" is the set searched,
"starts" the renames per candidate:

| Variants        | Starts | Margin |          Tuned |         Study | Search wall |
| --------------- | -----: | -----: | -------------: | ------------: | ----------: |
| 0 and 1 bit (5) |      4 |    0 B |  -63.5 ± 9.3 B | -13.8 ± 6.0 B |      45.3 s |
| 0 and 1 bit (5) |      4 |    2 B |  -60.4 ± 9.2 B | -14.6 ± 5.9 B |      40.0 s |
| 0 and 1 bit (5) |      4 |    4 B |  -53.4 ± 9.8 B |  -9.5 ± 5.9 B |      45.2 s |
| all 16          |      2 |    0 B | -52.4 ± 10.3 B | -17.6 ± 5.9 B |      58.2 s |
| all 16          |      4 |    0 B |  -86.5 ± 8.5 B | -18.6 ± 6.0 B |     104.3 s |
| all 16          |      8 |    0 B | -71.8 ± 11.0 B | -15.3 ± 6.0 B |     204.2 s |

The 5-variant rows and the 16-variant, 4-start row ran before the vm-oracle
gate, which refused nothing in any later run. Every tuning row ran before
the module-mode rule, which only takes picks away: it cut tuned from 15
picks to 9. The chosen procedure is all 16 variants, 4 starts, no margin.
Its final run, on 14 cores:

| Set      | Files picked | climb.ts total |           vs main | Search wall |
| -------- | -----------: | -------------: | ----------------: | ----------: |
| tuned    |      9 of 26 |        75818 B |     -62.7 ± 8.8 B |      31.3 s |
| study    |      7 of 25 |        42249 B |     -18.6 ± 6.0 B |      11.7 s |
| held out |      5 of 19 |        57800 B | **+14.3 ± 7.4 B** |      21.9 s |

Held out grew. The procedure helps tuned and study, the sets that fixed it,
and hurts the one it never saw, so it fails the keep rule. The held-out run happened once,
at `d2fe159`, and nothing changed after it; that number is spent, and a
retuned search would need a new held-out set to claim anything.

A likely reason, not tested: a mean over 4 starts has twice the standard
error of climb.ts's mean over 16, so a search pick that wins by 1 to 3 B
is often noise. On study, 2 of 7 picks judged worse than the default
(+1.6 and +0.5 B), and a 2 or 4 B margin didn't improve study.

## Also declined

- **Naming seeds and stored allocations.** climb.ts treats the minifier's
  naming as one random start, because the site renames every script with
  renameForBrotli afterwards. A seed changes only that start, so the judge
  can't see it. Choosing the best of climb's own 16 starts per file would
  move tuned from 75862 to 75709 B and study from 42237 to 42181 B, but
  that's selected on the measurement itself, and the lever belongs to the
  site's rename step, which picks its start from whatever shave prints.
- **HTML attribute order.** All 74 corpus pages are tuned, so there's no
  study or held-out HTML to check a search against. On tuned, ordering
  attributes by name alone moved the 74 pages from 979694 to 979400 B
  (-294 B; 72 pages changed, 47 of them smaller); the best per page was
  979139 B (-555 B), in-sample.
- **Guard compaction.** PR 25's `compact_guards` merged
  `if(a)return;if(b)return`, which main does by default since PR 33, and
  dropped unused catch bindings, which is a pass for climb.ts to judge, not
  a pick.

## Reproduce

```sh
cargo build --release -p shave_ecma_minifier --example minify_ecma
bun tasks/js/climb.ts save before.json     # on main
bun tasks/js/pick.ts search before.json tuned study [--write]
bun tasks/js/pick.ts sum before.json heldout
```

`--write` puts tuned picks in `tasks/corpus/corpus.json` as
`"pick": {"variant": N}`; the driver and `tasks/js/compress.ts` replay them.
A refreeze drops them, because a pick is only good for the bytes it was
searched on. This branch keeps the corpus without picks.

Checks at `d2fe159`, with the 9 tuned picks in place: the driver changed
exactly those 9 scripts, each byte-identical to the searched output. With
the picks stripped, the driver's output matched main's on all 398 outputs.
The vm oracle, `roundtrip.ts` and `mangle.ts` failed only where main does
(horizon-1.js outside the dialect, horizon-3.js source-failed), and the
corpus oracle passed all 327 CSS, HTML, JSON, SVG and XML files.
