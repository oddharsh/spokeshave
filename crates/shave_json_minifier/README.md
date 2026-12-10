# shave_json_minifier

Minifies aadhar.sh's own JSON files. Our own parser and printer in one pass,
with no serde in the crate (serde_json is a dev-dependency, used only as an
independent reader in tests).

## What it does

- Drops whitespace between tokens.
- Rewrites escapes that have a shorter literal form: `\/` to `/`, `é` to
  `é`, a `😀` pair to the raw character, `"` to `\"`.
  Control characters stay escaped, and so do ` ` and ` `, so the
  text stays safe to paste into a script.
- Respells a number that has a fraction or an exponent while keeping its exact
  decimal value: `1.50` to `1.5`, `1.0` to `1`, `1E+03` to `1e3`, `-0.0` to `-0`.
  Plain form stays plain and exponent form stays exponent form, so no rounding
  question can come up. Integer literals ship as written (`9007199254740993`
  keeps every digit, and `1000000` never becomes `1e6`).

## What it refuses

Duplicate keys (compared after decoding, so `"a"` and `"a"` collide), lone
surrogates, raw control characters in strings, nesting past 256, and anything
RFC 8259 rejects (`01`, `.5`, `1.`, trailing commas, trailing content). The
site has none of these; a refusal fails the run.

## Unsafe assumptions

- `1.0` to `1` is a no-op for JSON.parse, which is every reader the site has.
  A reader that types integers apart from floats (serde_json, Python's `json`)
  would see an int where it saw a float. The corpus has no such number today.
- A BOM is not stripped; it is refused as an unexpected value.

## Measured

On 2026-12-07, all 226 staged JSON files are already byte-identical to
`JSON.stringify(JSON.parse(file))`, so this crate saves 0 B on the corpus. Its
output is byte-identical to its input on every file, in about 1 µs per KB
(750 KB `search-index.json` in 640 µs, serial, release).

## Testing

```sh
cargo test -p shave_json_minifier
bun tasks/oracle.ts ~/noodling/shave-corpus/corpus.json <out-dir> json
```

`tests/fixtures/<case>/{input,output}.json` pins the exact output, and each
pair must read as the same value under serde_json, with numbers compared as
f64 bits.
