# Precompute verified wire encodings

Run this offline against a clean, untrained site build. The site still produces
every asset itself. The pack supplies only compressed streams. A lookup requires
the SHA-256 of the final bytes and, for DCZ, the SHA-256 of the entire decoded
dictionary. Decode each hit with an output limit and compare it to the live
bytes. A missing record needs normal compression. A corrupt pack or wrong
decoded result fails the build. Include the pack version in local encoder keys.

Use separate clean directories for the reference and integration builds.
Use the same Bun revision as the site and Node 26 for a second Zstandard search.
The Rust encoder is only needed during training. The price task builds a
variant of the pinned Brotli encoder in a temporary directory, with extra
literal cost estimates and parse iterations.

```sh
export SITE=/absolute/path/to/reference-site
public="$SITE/.build/public"
out=$(mktemp -d)
cargo build --release --locked -p shave --example encode
bun tasks/price.ts
bun tasks/twins.ts "$public" "$out/br" "$out/shave-fields.json" --photos
bun tasks/deltas.ts "$public" "$out/bun" train
node tasks/deltas.ts "$public" "$out/node" train
bun tasks/deltas.ts "$public" "$out/delta" combine "$out/bun" "$out/node"
bun tasks/pack.ts "$out/br" "$out/delta" "$out/shave.pack"
```

The delta scorer exits 1 for any tie or loss, including individual training
runs. Check that both groups finished and that their counts match the inventory
before combining. Exceptions or missing inputs invalidate the run. The combined
search starts with the reference frame and verifies every alternative.
For a built candidate run
`bun tasks/deltas.ts /path/to/candidate/.build/public "$out/delta" check`
with SITE still pointing at the reference.

The photo mode permits moving one field inside a photo record when encoding
alone ties. The plan is keyed by the digest of the original compact JSON.
Apply it only to single photo records and the values of the metadata index.
Ordering is observable to enumerators. Never opt in a consumer that relies on
field order. No other decoded asset should change. Compare both public trees,
verify every twin and compare parsed photo data before adopting a new pack.
