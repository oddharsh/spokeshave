//! Each `tests/fixtures/<case>/input.json` minifies to `output.json` byte for
//! byte, and both parse to the same value under serde_json, a reader this crate
//! doesn't share code with. Numbers compare as f64 bit patterns, the way
//! JSON.parse sees them: `1.0` and `1` are one value there, though serde_json
//! types them apart.

use std::fs;

use shave_json_minifier::{Options, minify};

#[test]
fn fixtures() {
    let mut cases = 0;
    for entry in fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures")).expect("fixtures dir") {
        let dir = entry.expect("fixture entry").path();
        let input = fs::read_to_string(dir.join("input.json")).expect("input.json");
        let expected = fs::read_to_string(dir.join("output.json")).expect("output.json");
        let actual = minify(&input, &Options::default()).unwrap_or_else(|e| panic!("{}: {e:?}", dir.display()));
        assert_eq!(actual, expected, "{}", dir.display());
        let before: serde_json::Value = serde_json::from_str(&input).expect("input parses");
        let after: serde_json::Value = serde_json::from_str(&actual).expect("output parses");
        assert_eq!(as_doubles(before), as_doubles(after), "{}", dir.display());
        cases += 1;
    }
    assert_eq!(cases, 4);
}

/// Replaces each number with its f64 bits, so -0 and 0 stay apart and 1.0 and 1 meet.
fn as_doubles(value: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Number(n) => Value::from(n.as_f64().expect("finite").to_bits()),
        Value::Array(items) => Value::Array(items.into_iter().map(as_doubles).collect()),
        Value::Object(map) => Value::Object(map.into_iter().map(|(k, v)| (k, as_doubles(v))).collect()),
        other => other,
    }
}

fn refusal(source: &str) -> String {
    let errors = minify(source, &Options::default()).expect_err(source);
    assert_eq!(errors.len(), 1);
    errors[0].message.clone()
}

#[test]
fn refuses() {
    assert_eq!(refusal(r#"{"a":1,"a":2}"#), "duplicate key (JSON.parse keeps the last, other readers the first)");
    // The duplicate check compares decoded keys, so an escaped spelling still collides.
    assert_eq!(refusal(r#"{"a":1,"\u0061":2}"#), "duplicate key (JSON.parse keeps the last, other readers the first)");
    assert_eq!(refusal(r#"["\ud800"]"#), "lone high surrogate");
    assert_eq!(refusal(r#"["\udc00"]"#), "lone low surrogate");
    assert_eq!(refusal("[\"a\tb\"]"), "raw control character in a string");
    assert_eq!(refusal("[01]"), "expected `,` or `]`");
    assert_eq!(refusal("[.5]"), "expected a JSON value");
    assert_eq!(refusal("[1.]"), "invalid number");
    assert_eq!(refusal("[1,]"), "expected a JSON value");
    assert_eq!(refusal("{} {}"), "trailing content after the top-level value");
    assert_eq!(refusal(r#"["\x"]"#), "invalid escape");
    assert_eq!(refusal(&"[".repeat(257)), "nesting deeper than 256");
}

#[test]
fn depth_limit_edge() {
    // 256 nested arrays is the deepest accepted input; 257 is refused above.
    let source = format!("{}{}", "[".repeat(256), "]".repeat(256));
    assert_eq!(minify(&source, &Options::default()).expect("256 deep"), source);
}

#[test]
fn keys_in_sibling_objects_may_repeat() {
    assert_eq!(minify(r#"[{"a":1},{"a":2}]"#, &Options::default()).expect("valid"), r#"[{"a":1},{"a":2}]"#);
}
