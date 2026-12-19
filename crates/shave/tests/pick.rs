//! The driver replays a manifest's JS pick and refuses one it can't read.

use std::sync::atomic::{AtomicUsize, Ordering};

/// Each call writes its own copy, since tests run in parallel.
fn input(pick: &str) -> shave::Input {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("shave-pick-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join(format!("{}.js", CALLS.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&source, "x(function(){const a=[1];h(a,a)})").expect("write source");
    let manifest = format!(r#"{{"rel":"a.js","kind":"js","source":{:?}{pick}}}"#, source.display().to_string());
    serde_json::from_str(&manifest).expect("a manifest entry")
}

fn code(pick: &str) -> Result<String, Vec<String>> {
    let (mut outputs, ..) = shave::run(vec![input(pick)], None);
    let output = outputs.pop().expect("one output");
    output.code.ok_or(output.errors)
}

#[test]
fn replays_the_variant_a_manifest_picks() {
    assert_eq!(code("").unwrap(), "x(function(){let n=[1];h(n,n)});");
    assert_eq!(code(r#","pick":{"variant":0}"#).unwrap(), "x(function(){let n=[1];h(n,n)});");
    assert_eq!(code(r#","pick":{"variant":8}"#).unwrap(), "x(function(){const n=[1];h(n,n)});");
}

#[test]
fn refuses_a_variant_past_the_last() {
    assert_eq!(code(r#","pick":{"variant":16}"#).unwrap_err(), ["pick variant must be 0 to 15, got 16; rerun tasks/js/pick.ts at 0..0"]);
    let typo: Result<shave::Input, _> = serde_json::from_str(r#"{"rel":"a.js","kind":"js","source":"a.js","pick":{"varient":8}}"#);
    assert!(typo.unwrap_err().to_string().contains("unknown field `varient`"));
}
