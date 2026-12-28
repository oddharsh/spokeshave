# Native choices for site 93f9ec808

These are the selected plans for the 1,125 dictionary and 473 Brotli wins
in [Eight-pass JavaScript search](../../docs/dictionary-picks.md#eight-pass-javascript-search).
Use the matching staged inputs from the local passes-replay archive.
The site source, build adapter, input snapshots and encoded frames are
outside this directory. No portfolio output is needed to print the plans.

From the Spokeshave root, set INPUTS to the absolute path of the extracted
inputs directory. Run the following to check all 321 inputs and regenerated
outputs in a fresh directory.

```sh
cargo build --release --offline -p shave --example site
SHAVE=$PWD
work=$(mktemp -d)
ln -s "${INPUTS:?set INPUTS first}" "$work/inputs"
(
  cd "$work" &&
  "$SHAVE/target/release/examples/site" "$SHAVE/bench/site-93f9ec808/native.json" out &&
  shasum -a 256 -c "$SHAVE/bench/site-93f9ec808/SHA256SUMS"
)
```

For the full build, use native.json, classes.json and coverage.json in the
adapter's .replay directory. The latter two record the prior class allocation
and the logical files for the Brotli comparison. Follow the archive's build
instructions and retrain both compression caches in empty directories.
The checksums cover the native stage only. The site still hashes importers
and generates additional files after this stage.
