# Rust crates (shave)

`shave` minifies aadhar.sh's own text assets: JS, CSS, HTML, JSON, SVG and XML.
It is a dialect minifier. Its inputs are only the site's files, so a crate may
refuse a construct the site doesn't use instead of handling it, and every
refusal is a check that fails the run. Read the code before trusting prose,
this file included.

## Layout (after swc-next)

- One crate per language and layer: `shave_<lang>_<layer>` (`shave_css_minifier`,
  `shave_ecma_dialect`). `shave` is the driver; `shave_diagnostics` is the error type.
- Every minifier crate exposes `pub fn minify(source: &str, options: &Options)
  -> Result<String, Vec<Diagnostic>>`. `Options` gains fields with defaults.
- Each crate has a README (purpose, what it does, what it refuses, the unsafe
  assumptions it makes, how to test), `examples/`, and `tests/fixtures/<case>/`
  with `input.*`, a hand-maintained `output.*`, and optional `options.json`.
- Private crates use version `0.0.0`. Dependencies are exact pins in the root
  `[workspace.dependencies]`; crates use `{ workspace = true }`.

## Checks

- `cargo test --workspace` for fixtures and unit tests (keep inputs small, one
  case per input).
- The real check is the oracle over the whole site:

  ```sh
  SITE=~/noodling/site bun tasks/corpus.ts > ~/noodling/shave-corpus/corpus.json
  cargo build --release -p shave --example site
  ./target/release/examples/site ~/noodling/shave-corpus/corpus.json <out-dir>
  bun tasks/oracle.ts ~/noodling/shave-corpus/corpus.json <out-dir> [kind...]
  ```

  `tasks/oracle/<kind>.ts` holds each kind's oracle. An oracle never calls the
  Rust crate it checks, and it gets a planted-mutation control showing it can fail.
