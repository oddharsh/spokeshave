# shave_wasm

WebAssembly ABI over the six `shave` minifier crates and `shave_names` custom-property renaming, so Bun and Node callers (including Cloudflare Workers Builds) run `shave` synchronously without a Rust toolchain or platform-specific native addon.

## Build

```sh
cargo build --release --target wasm32-unknown-unknown -p shave_wasm
cp target/wasm32-unknown-unknown/release/shave_wasm.wasm src/shave.wasm
```

## Exports

- `alloc(len) -> ptr`, `dealloc(ptr, len)`: linear-memory byte buffers for inputs.
- `result_ptr() -> ptr`, `result_len() -> len`: UTF-8 output or error text from the last call.
- `minify_js(ptr, len, module) -> 1 | 0`
- `minify_css(ptr, len, custom_media_ptr, custom_media_len, beyond_lightning) -> 1 | 0`
- `minify_html(ptr, len, omit_head_body) -> 1 | 0`
- `minify_json(ptr, len) -> 1 | 0`
- `minify_xml(ptr, len) -> 1 | 0`
- `rename_custom_properties(ptr, len) -> 1 | 0` (JSON input `{ files, shell, floor }`, JSON output `{ changed, map, dropped }`).
