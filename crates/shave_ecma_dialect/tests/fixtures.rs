//! Each tests/fixtures/<case>/input.js is checked as a script, and the result
//! must equal its output.txt exactly.

use std::{fs, path::Path};

use shave_ecma_dialect::{SourceKind, check};
use shave_ecma_parser::OUTSIDE;

fn render(source: &str) -> String {
    match check(source, SourceKind::Script) {
        Ok(facts) => {
            let join = |names: &std::collections::BTreeSet<String>| names.iter().cloned().collect::<Vec<_>>().join(", ");
            format!(
                "accepted\nwrites:{}\nreads:{}\ndynamic global read: {}",
                prefixed(&join(&facts.global_writes)),
                prefixed(&join(&facts.global_reads)),
                if facts.dynamic_global_read { "yes" } else { "no" }
            )
        }
        Err(errors) => {
            let message = &errors[0].message;
            match message.strip_prefix(OUTSIDE) {
                Some(reason) => format!("refused: {reason}"),
                None => format!("syntax error: {message}"),
            }
        }
    }
}

fn prefixed(list: &str) -> String {
    if list.is_empty() { String::new() } else { format!(" {list}") }
}

#[test]
fn fixtures() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut cases: Vec<_> = fs::read_dir(&root).expect("fixtures dir").map(|e| e.expect("entry").path()).collect();
    cases.sort();
    let mut failures = Vec::new();
    for case in &cases {
        let source = fs::read_to_string(case.join("input.js")).expect("input.js");
        let want = fs::read_to_string(case.join("output.txt")).expect("output.txt");
        let got = render(&source);
        if got.trim_end() != want.trim_end() {
            failures.push(format!("{}:\n  want {want:?}\n  got  {got:?}", case.file_name().unwrap().to_string_lossy()));
        }
    }
    assert_eq!(cases.len(), 19);
    assert!(failures.is_empty(), "{} of {} fixtures differ:\n{}", failures.len(), cases.len(), failures.join("\n"));
}
