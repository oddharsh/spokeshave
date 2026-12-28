//! Synchronous WebAssembly ABI for `shave` (JS, CSS, HTML, JSON, SVG/XML,
//! and whole-tree CSS custom-property renaming).

use std::borrow::Cow;
use std::mem::ManuallyDrop;
use std::ptr::NonNull;
use std::sync::Mutex;

use rustc_hash::FxHashSet;
use serde::{Deserialize, Serialize};
use shave_diagnostics::Diagnostic;
use shave_ecma_minifier::SourceKind;

static RESULT: Mutex<Vec<u8>> = Mutex::new(Vec::new());

fn store_bytes(bytes: Vec<u8>) {
    *RESULT.lock().expect("result lock") = bytes;
}

fn finish(outcome: Result<String, Vec<Diagnostic>>) -> u32 {
    match outcome {
        Ok(text) => {
            store_bytes(text.into_bytes());
            1
        }
        Err(errors) => {
            let joined = errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ");
            store_bytes(joined.into_bytes());
            0
        }
    }
}

fn finish_error(message: String) -> u32 {
    store_bytes(message.into_bytes());
    0
}

unsafe fn read_utf8<'a>(ptr: *const u8, len: usize) -> Result<&'a str, String> {
    if len == 0 {
        return Ok("");
    }
    // SAFETY: Caller passed a buffer allocated in linear memory by `alloc`.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).map_err(|e| format!("invalid utf-8: {e}"))
}

/// Allocate `len` bytes in linear memory for passing an input string into WASM.
#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return NonNull::dangling().as_ptr();
    }
    let mut buf = ManuallyDrop::new(vec![0u8; len]);
    buf.as_mut_ptr()
}

/// Free a buffer previously returned by [`alloc`].
///
/// # Safety
/// `ptr` and `len` must match a prior [`alloc`] call and must not be freed twice.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    if len == 0 {
        return;
    }
    // SAFETY: Caller guarantees `(ptr, len)` came from `alloc(len)`.
    unsafe {
        drop(Vec::from_raw_parts(ptr, len, len));
    }
}

/// Pointer to the UTF-8 output (or diagnostic message) produced by the last call.
#[unsafe(no_mangle)]
pub extern "C" fn result_ptr() -> *const u8 {
    RESULT.lock().expect("result lock").as_ptr()
}

/// Byte length of the UTF-8 output (or diagnostic message) produced by the last call.
#[unsafe(no_mangle)]
pub extern "C" fn result_len() -> usize {
    RESULT.lock().expect("result lock").len()
}

/// Minify JavaScript (`module != 0` for ES modules, `0` for classic scripts).
///
/// # Safety
/// `(ptr, len)` must point to valid bytes in linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn minify_js(ptr: *const u8, len: usize, module: u32) -> u32 {
    let source = match unsafe { read_utf8(ptr, len) } {
        Ok(s) => s,
        Err(e) => return finish_error(e),
    };
    let kind = if module != 0 { SourceKind::Module } else { SourceKind::Script };
    finish(shave_ecma_minifier::minify(source, &shave_ecma_minifier::Options { kind }))
}

/// Minify CSS. When `custom_media_len == 0`, uses `SITE_CUSTOM_MEDIA`.
///
/// # Safety
/// `(ptr, len)` and `(custom_media_ptr, custom_media_len)` must point to valid bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn minify_css(ptr: *const u8, len: usize, custom_media_ptr: *const u8, custom_media_len: usize, beyond_lightning: u32) -> u32 {
    let source = match unsafe { read_utf8(ptr, len) } {
        Ok(s) => s,
        Err(e) => return finish_error(e),
    };
    let custom_media = if custom_media_len == 0 {
        Cow::Borrowed(shave_css_minifier::SITE_CUSTOM_MEDIA)
    } else {
        match unsafe { read_utf8(custom_media_ptr, custom_media_len) } {
            Ok(s) => Cow::Owned(s.to_owned()),
            Err(e) => return finish_error(e),
        }
    };
    let options = shave_css_minifier::Options { custom_media, beyond_lightning: beyond_lightning != 0 };
    finish(shave_css_minifier::minify(source, &options))
}

/// Minify HTML.
///
/// # Safety
/// `(ptr, len)` must point to valid bytes in linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn minify_html(ptr: *const u8, len: usize, omit_head_body: u32) -> u32 {
    let source = match unsafe { read_utf8(ptr, len) } {
        Ok(s) => s,
        Err(e) => return finish_error(e),
    };
    let options = shave_html_minifier::Options { omit_head_body_start_tags: omit_head_body != 0, ..Default::default() };
    finish(shave_html_minifier::minify(source, &options))
}

/// Validate and compact JSON.
///
/// # Safety
/// `(ptr, len)` must point to valid bytes in linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn minify_json(ptr: *const u8, len: usize) -> u32 {
    let source = match unsafe { read_utf8(ptr, len) } {
        Ok(s) => s,
        Err(e) => return finish_error(e),
    };
    finish(shave_json_minifier::minify(source, &shave_json_minifier::Options::default()))
}

/// Minify SVG or XML.
///
/// # Safety
/// `(ptr, len)` must point to valid bytes in linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn minify_xml(ptr: *const u8, len: usize) -> u32 {
    let source = match unsafe { read_utf8(ptr, len) } {
        Ok(s) => s,
        Err(e) => return finish_error(e),
    };
    finish(shave_xml_minifier::minify(source, &shave_xml_minifier::Options::default()))
}

#[derive(Deserialize)]
struct CustomPropsRequest {
    files: Vec<(String, String)>,
    shell: Vec<String>,
    floor: usize,
}

#[derive(Serialize)]
struct CustomPropsResponse {
    changed: Vec<(String, String)>,
    map: Vec<(String, String)>,
    dropped: Vec<String>,
}

/// Rename CSS custom properties across a whole staged tree (JSON in, JSON out).
///
/// # Safety
/// `(ptr, len)` must point to valid UTF-8 JSON bytes in linear memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rename_custom_properties(ptr: *const u8, len: usize) -> u32 {
    let payload = match unsafe { read_utf8(ptr, len) } {
        Ok(s) => s,
        Err(e) => return finish_error(e),
    };
    let req: CustomPropsRequest = match serde_json::from_str(payload) {
        Ok(req) => req,
        Err(e) => return finish_error(format!("custom_properties json: {e}")),
    };
    let originals: Vec<String> = req.files.iter().map(|(_, text)| text.clone()).collect();
    let files: Vec<shave_names::File> = req.files.into_iter().map(|(rel, text)| shave_names::File { rel, text }).collect();
    let shell: FxHashSet<String> = req.shell.into_iter().collect();
    match shave_names::custom_properties::rename(files, &shell, req.floor) {
        Ok(renamed) => {
            let changed: Vec<(String, String)> =
                renamed.files.into_iter().zip(originals).filter_map(|(f, before)| (f.text != before).then_some((f.rel, f.text))).collect();
            let resp = CustomPropsResponse { changed, map: renamed.map, dropped: renamed.dropped };
            match serde_json::to_string(&resp) {
                Ok(json) => {
                    store_bytes(json.into_bytes());
                    1
                }
                Err(e) => finish_error(format!("custom_properties serialize: {e}")),
            }
        }
        Err(errors) => finish(Err(errors)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_all_kinds() {
        let js = "(() => { const total = 1 + 2; console.log(total); })();";
        let ptr = alloc(js.len());
        unsafe {
            std::ptr::copy_nonoverlapping(js.as_ptr(), ptr, js.len());
            assert_eq!(minify_js(ptr, js.len(), 0), 1);
            dealloc(ptr, js.len());
        }
        let out = String::from_utf8(RESULT.lock().unwrap().clone()).unwrap();
        assert_eq!(out, "(()=>{let l=3;console.log(l)})();");
    }
}
