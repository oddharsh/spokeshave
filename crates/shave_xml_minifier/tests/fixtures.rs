//! Each `tests/fixtures/<case>/input.{svg,xml}` minifies to its `output.*`
//! byte for byte, and minifying the output again changes nothing.

use std::fs;

use shave_xml_minifier::{Options, minify};

#[test]
fn fixtures() {
    let mut cases = 0;
    for entry in fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures")).expect("fixtures dir") {
        let dir = entry.expect("fixture entry").path();
        let extension = if dir.join("input.svg").exists() { "svg" } else { "xml" };
        let input = fs::read_to_string(dir.join(format!("input.{extension}"))).expect("input");
        let expected = fs::read_to_string(dir.join(format!("output.{extension}"))).expect("output");
        let actual = minify(&input, &Options::default()).unwrap_or_else(|e| panic!("{}: {e:?}", dir.display()));
        assert_eq!(actual, expected, "{}", dir.display());
        assert_eq!(minify(&actual, &Options::default()).expect("output reparses"), actual, "{} is not a fixed point", dir.display());
        cases += 1;
    }
    assert_eq!(cases, 5);
}

fn refusal(source: &str) -> String {
    let errors = minify(source, &Options::default()).expect_err(source);
    assert_eq!(errors.len(), 1);
    errors[0].message.clone()
}

#[test]
fn refuses() {
    assert_eq!(refusal("<!DOCTYPE svg><svg/>"), "DOCTYPE (the site ships none)");
    assert_eq!(refusal(r#"<!DOCTYPE x [<!ENTITY a "b">]><x/>"#), "DOCTYPE (the site ships none)");
    assert_eq!(refusal("<a>&nbsp;</a>"), "entity `&nbsp;` (only the 5 predefined and numeric references)");
    assert_eq!(refusal("<a>&#0;</a>"), "bad character reference `&#0;`");
    assert_eq!(refusal("<?xml-stylesheet href=\"a\"?><a/>"), "processing instruction (the site ships none)");
    assert_eq!(refusal("<a><?pi x?></a>"), "markup declaration or processing instruction inside an element");
    assert_eq!(refusal("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a/>"), "an encoding other than UTF-8");
    assert_eq!(refusal("<a><b></a>"), "`</a>` closes `<b>`");
    assert_eq!(refusal(r#"<a x="1" x="2"/>"#), "duplicate attribute `x`");
    assert_eq!(refusal(r#"<a x="1"y="2"/>"#), "expected whitespace before an attribute");
    assert_eq!(refusal("<a>x]]>y</a>"), "`]]>` in text");
    assert_eq!(refusal("<a><!-- a -- b --></a>"), "`--` inside a comment");
    assert_eq!(refusal("<a/><b/>"), "content after the root element");
    assert_eq!(refusal("<a>&amp</a>"), "`&` without `;`");
    assert_eq!(refusal(r#"<svg><path d="M1e3 0"/></svg>"#), "path data: exponent at byte 2 (the site's paths have none)");
    assert_eq!(refusal(&format!("{}{}", "<a>".repeat(257), "</a>".repeat(257))), "nesting deeper than 256");
}

#[test]
fn depth_limit_edge() {
    let source = format!("{}<a/>{}", "<a>".repeat(255), "</a>".repeat(255));
    assert_eq!(minify(&source, &Options::default()).expect("256 deep"), source);
}

#[test]
fn path_data_only_on_path_elements() {
    // `d` means path data only on <path>; elsewhere it is left alone.
    assert_eq!(
        minify(r#"<svg><glyph d="M 0.50 1"/><path d="M 0.50 1"/></svg>"#, &Options::default()).unwrap(),
        r#"<svg><glyph d="M 0.50 1"/><path d="M.5 1"/></svg>"#
    );
}
