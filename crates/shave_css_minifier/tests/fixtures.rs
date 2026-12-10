//! Each `tests/fixtures/<case>/input.css` minifies to its hand-checked
//! `output.css`, byte for byte.

use std::fs;

#[test]
fn fixtures() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut cases: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    cases.sort();
    assert!(cases.len() >= 10, "fixtures went missing: {}", cases.len());
    let mut failures = Vec::new();
    for case in &cases {
        let input = fs::read_to_string(case.join("input.css")).unwrap();
        let expected = fs::read_to_string(case.join("output.css")).unwrap_or_default();
        let actual = shave_css_minifier::minify(&input, &Default::default())
            .unwrap_or_else(|e| format!("ERROR {e:?}"));
        if actual != expected.trim_end_matches('\n') {
            failures.push(format!(
                "{}:\n  expected {}\n  actual   {actual}",
                case.display(),
                expected.trim_end()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
