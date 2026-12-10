//! Every `tests/fixtures/<case>/input.html` minifies to its `output.html`.
//! Most cases copy the site's contract test for html-minify.ts; a case with an
//! `options.json` turns on the bespoke flag it names.

use std::fs;
use std::path::Path;

#[test]
fn fixtures() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut cases: Vec<_> = fs::read_dir(&root)
        .expect("fixtures dir")
        .map(|e| e.expect("entry").path())
        .collect();
    cases.sort();
    assert!(cases.len() >= 30, "only {} fixtures", cases.len());
    let mut failed = Vec::new();
    for case in &cases {
        let input = fs::read_to_string(case.join("input.html")).expect("input.html");
        let want = fs::read_to_string(case.join("output.html")).expect("output.html");
        // options.json holds one flag; the crate has no JSON parser to read more
        let options_json = fs::read_to_string(case.join("options.json")).unwrap_or_default();
        let options = shave_html_minifier::Options {
            omit_head_body_start_tags: options_json.contains("\"omit_head_body_start_tags\": true"),
            ..Default::default()
        };
        match shave_html_minifier::minify(&input, &options) {
            Ok(got) if got == want => {}
            Ok(got) => failed.push(format!("{}: got {got:?}, want {want:?}", case.display())),
            Err(d) => failed.push(format!("{}: refused {d:?}", case.display())),
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
