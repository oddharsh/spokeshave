// Synchronous WebAssembly bridge to the `shave` Rust minifiers (JS, CSS, HTML,
// JSON, SVG/XML, and whole-tree CSS custom-property renaming).
//
// Shipping a single `wasm32-unknown-unknown` binary avoids platform-specific
// native addons and works identically on macOS arm64, GitHub Actions ARM64,
// and Cloudflare Workers Builds Linux x64 with zero Rust toolchain at deploy.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

type ShaveExports = {
  memory: WebAssembly.Memory;
  alloc: (len: number) => number;
  dealloc: (ptr: number, len: number) => void;
  result_ptr: () => number;
  result_len: () => number;
  minify_js: (ptr: number, len: number, module: number) => number;
  minify_css: (
    ptr: number,
    len: number,
    customMediaPtr: number,
    customMediaLen: number,
    beyondLightning: number,
  ) => number;
  minify_html: (ptr: number, len: number, omitHeadBody: number) => number;
  minify_json: (ptr: number, len: number) => number;
  minify_xml: (ptr: number, len: number) => number;
  rename_custom_properties: (ptr: number, len: number) => number;
};

const encoder = new TextEncoder();
const decoder = new TextDecoder();

let cachedExports: ShaveExports | undefined;
let cachedVersion: string | undefined;

const wasmBytes = (): Buffer =>
  readFileSync(new URL("./shave.wasm", import.meta.url));

/** Stable content hash of the bundled `shave.wasm` binary (16 hex chars). */
export const shaveVersion = (): string => {
  if (cachedVersion === undefined) {
    cachedVersion = createHash("sha256")
      .update(wasmBytes())
      .digest("hex")
      .slice(0, 16);
  }
  return cachedVersion;
};

const exportsOf = (): ShaveExports => {
  if (cachedExports !== undefined) return cachedExports;
  const instance = new WebAssembly.Instance(
    new WebAssembly.Module(wasmBytes()),
  );
  cachedExports = instance.exports as unknown as ShaveExports;
  return cachedExports;
};

const writeBuffer = (
  wasm: ShaveExports,
  text: string,
): [ptr: number, len: number] => {
  const bytes = encoder.encode(text);
  const ptr = wasm.alloc(bytes.length);
  if (bytes.length > 0) {
    new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
  }
  return [ptr, bytes.length];
};

const readResult = (wasm: ShaveExports, ok: number, kind: string): string => {
  const ptr = wasm.result_ptr();
  const len = wasm.result_len();
  const text = decoder.decode(new Uint8Array(wasm.memory.buffer, ptr, len));
  if (ok === 0) throw new Error(`shave(${kind}): ${text}`);
  return text;
};

const callOne = (
  kind: string,
  source: string,
  invoke: (wasm: ShaveExports, ptr: number, len: number) => number,
): string => {
  const wasm = exportsOf();
  const [ptr, len] = writeBuffer(wasm, source);
  try {
    return readResult(wasm, invoke(wasm, ptr, len), kind);
  } finally {
    wasm.dealloc(ptr, len);
  }
};

export const minifyJs = (
  source: string,
  options: { module?: boolean } = {},
): string =>
  callOne("js", source, (wasm, ptr, len) =>
    wasm.minify_js(ptr, len, options.module ? 1 : 0),
  );

export const minifyCss = (
  source: string,
  options: { customMedia?: string; beyondLightning?: boolean } = {},
): string => {
  const wasm = exportsOf();
  const [srcPtr, srcLen] = writeBuffer(wasm, source);
  const customMedia = options.customMedia;
  const [cmPtr, cmLen] =
    customMedia !== undefined ? writeBuffer(wasm, customMedia) : [0, 0];
  try {
    const ok = wasm.minify_css(
      srcPtr,
      srcLen,
      cmPtr,
      cmLen,
      options.beyondLightning ? 1 : 0,
    );
    return readResult(wasm, ok, "css");
  } finally {
    if (customMedia !== undefined) wasm.dealloc(cmPtr, cmLen);
    wasm.dealloc(srcPtr, srcLen);
  }
};

export const minifyHtml = (
  source: string,
  options: { omitHeadBodyStartTags?: boolean } = {},
): string =>
  callOne("html", source, (wasm, ptr, len) =>
    wasm.minify_html(ptr, len, options.omitHeadBodyStartTags ? 1 : 0),
  );

export const minifyJson = (source: string): string =>
  callOne("json", source, (wasm, ptr, len) => wasm.minify_json(ptr, len));

export const minifyXml = (source: string): string =>
  callOne("xml", source, (wasm, ptr, len) => wasm.minify_xml(ptr, len));

export type CustomPropertiesResult = {
  changed: Map<string, string>;
  map: Map<string, string>;
  dropped: string[];
};

export const renameCustomProperties = (
  files: ReadonlyMap<string, string>,
  shell: ReadonlySet<string>,
  floor = 80,
): CustomPropertiesResult => {
  const payload = JSON.stringify({
    files: [...files],
    shell: [...shell],
    floor,
  });
  const json = callOne("custom-properties", payload, (wasm, ptr, len) =>
    wasm.rename_custom_properties(ptr, len),
  );
  const parsed = JSON.parse(json) as {
    changed: Array<[string, string]>;
    map: Array<[string, string]>;
    dropped: string[];
  };
  return {
    changed: new Map(parsed.changed),
    map: new Map(parsed.map),
    dropped: parsed.dropped,
  };
};
