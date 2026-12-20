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
