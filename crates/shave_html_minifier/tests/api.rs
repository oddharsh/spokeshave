//! Refusals and the inline-block seam.

use std::cell::RefCell;

use shave_html_minifier::{InlineKind, Options, minify};

#[test]
fn refuses_what_the_ts_gets_by_accident() {
    let refused = |s: &str| {
        minify(s, &Options::default()).unwrap_err()[0]
            .message
            .clone()
    };
    assert!(
        refused("<p>&#xD800;</p>").starts_with("numeric reference names no Unicode scalar value")
    );
    assert!(
        refused("<p>&#1114112;</p>").starts_with("numeric reference names no Unicode scalar value")
    );
    assert_eq!(
        refused("<p>&toString;</p>"),
        "&toString; names an Object.prototype property the TS would stringify"
    );
    assert_eq!(
        refused("<constructor>x</constructor>"),
        "<constructor> hits Object.prototype in the TS's OMIT_BEFORE table"
    );
    assert!(refused("<p d\u{e9}f=1>x</p>").starts_with("non-ASCII attribute name"));
    // the edge on the accepted side of each
    assert_eq!(
        minify("<p>&#x10FFFF;&#xD7FF;&tostring;</p>", &Options::default()).unwrap(),
        "<p>\u{10FFFF}\u{D7FF}&tostring;"
    );
}

#[test]
fn inline_callback_sees_trimmed_js_and_css_only() {
    let seen = RefCell::new(Vec::new());
    let upper = |kind: InlineKind, body: &str| {
        seen.borrow_mut().push((kind, body.to_owned()));
        Ok(body.to_uppercase())
    };
    let options = Options {
        inline: Some(&upper),
        ..Default::default()
    };
    let out = minify("<style> a{} </style><script type=module> x </script><script type=application/json> {} </script><script> y </script>", &options).unwrap();
    assert_eq!(
        out,
        "<style>A{}</style><script type=module>X</script><script type=application/json> {} </script><script>Y</script>"
    );
    assert_eq!(
        *seen.borrow(),
        vec![
            (InlineKind::Style, "a{}".to_owned()),
            (InlineKind::Script { module: true }, "x".to_owned()),
            (InlineKind::Script { module: false }, "y".to_owned()),
        ]
    );
}

#[test]
fn inline_callback_errors_fail_the_page() {
    let refuse =
        |_: InlineKind, _: &str| Err(vec![shave_html_minifier::Diagnostic::new("nope", 0, 0)]);
    let options = Options {
        inline: Some(&refuse),
        ..Default::default()
    };
    assert_eq!(
        minify("<style>a{}</style>", &options).unwrap_err()[0].message,
        "nope"
    );
    assert_eq!(
        minify("<p>no blocks</p>", &options).unwrap(),
        "<p>no blocks"
    );
}

#[test]
fn sota_extras_handles_json_and_style_attr_and_keeps_input_text() {
    let seen = RefCell::new(Vec::new());
    let hook = |kind: InlineKind, body: &str| {
        seen.borrow_mut().push((kind, body.to_owned()));
        Ok(body.replace(' ', ""))
    };
    let options = Options {
        omit_head_body_start_tags: true,
        sota_extras: true,
        inline: Some(&hook),
    };
    let out = minify(
        "<!doctype html><html><head><title>t</title></head><body><p style=\"color: red; \">hi</p><input type=\"text\" name=\"q\"><script type=\"application/ld+json\"> { \"a\": 1 } </script></body></html>",
        &options,
    )
    .unwrap();
    assert_eq!(
        out,
        "<!doctype html><html><title>t</title><p style=color:red;>hi</p><input name=q type=text><script type=application/ld+json>{\"a\":1}</script>"
    );
    assert_eq!(
        *seen.borrow(),
        vec![
            (InlineKind::StyleAttr, "color: red;".to_owned()),
            (InlineKind::Json, "{ \"a\": 1 }".to_owned()),
        ]
    );
}

#[test]
fn refuses_hook_output_that_ends_its_element() {
    let json = |kind: InlineKind, body: &str| match kind {
        InlineKind::Json => shave_json_minifier::minify(body, &Default::default()),
        _ => Ok(body.to_owned()),
    };
    let options = Options {
        sota_extras: true,
        inline: Some(&json),
        ..Default::default()
    };
    let page = r#"<script type=application/json>{ "a": "<\/script><img src=x onerror=alert(1)>" }</script>"#;
    assert_eq!(
        minify(page, &options).unwrap_err()[0].message,
        "the inline hook's output for a <script> body contains \"</script\", which would end the element early; fix the hook or leave this block out"
    );
    // the same hook on a body with nothing to unescape
    assert_eq!(
        minify(r#"<script type=application/json>{ "a": "<\/b>" }</script>"#, &options).unwrap(),
        r#"<script type=application/json>{"a":"</b>"}</script>"#
    );
}

#[test]
fn refuses_hook_output_that_opens_a_comment_or_closes_style() {
    let echo = |_: InlineKind, body: &str| Ok(body.replace("X", "<!--").replace("Y", "</STYLE"));
    let options = Options {
        inline: Some(&echo),
        ..Default::default()
    };
    let message = |s: &str| minify(s, &options).unwrap_err()[0].message.clone();
    assert_eq!(
        message("<script>X</script>"),
        "the inline hook's output for a <script> body contains \"<!--\", which would open a comment; fix the hook or leave this block out"
    );
    assert_eq!(
        message("<style>Y</style>"),
        "the inline hook's output for a <style> body contains \"</style\", which would end the element early; fix the hook or leave this block out"
    );
    // a style body may hold "<!--" (CSS ignores it) and a script body "</style"
    assert_eq!(
        minify("<style>X</style><script>Y</script>", &options).unwrap(),
        "<style><!--</style><script></STYLE</script>"
    );
}

#[test]
fn trims_space_beside_block_siblings_only() {
    let minified = |s: &str| minify(s, &Options::default()).unwrap();
    // a closed dialog isn't drawn, and a button is inline, so their spaces stay
    assert_eq!(
        minified("<span>a <div>b</div> c <dialog>d</dialog> e <button>f</button> g</span>"),
        "<span>a<div>b</div>c <dialog>d</dialog> e <button>f</button> g</span>"
    );
    // an omitted </p> still counts as a block sibling's end
    assert_eq!(
        minified("<p>x</p> <section>y</section> z"),
        "<p>x<section>y</section>z"
    );
}

#[test]
fn omits_table_end_tags_before_row_groups() {
    let minified = |s: &str| minify(s, &Options::default()).unwrap();
    assert_eq!(
        minified(
            "<table><thead><tr><th>h</th></tr></thead><tbody><tr><td>1</td></tr></tbody><tfoot><tr><td>f</td></tr></tfoot></table>"
        ),
        "<table><thead><tr><th>h<tbody><tr><td>1<tfoot><tr><td>f</table>"
    );
    assert_eq!(
        minified(
            "<table><tr><td>a</td><tr><th>b</th></tr><tbody><tr><td>c</td></tr></tbody></table>"
        ),
        "<table><tr><td>a<tr><th>b<tbody><tr><td>c</table>"
    );
}

#[test]
fn decodes_the_site_named_references() {
    assert_eq!(
        minify(
            "<p>&dagger;&Dagger;&check;&reg;&trade;&laquo;&raquo;&eacute;&agrave;&ccedil;&uuml;&ouml;&auml;&szlig;&ntilde;&frac12;&sup3;&infin;&ne;&asymp;&bull;&colon;</p>",
            &Options::default()
        )
        .unwrap(),
        "<p>\u{2020}\u{2021}\u{2713}\u{ae}\u{2122}\u{ab}\u{bb}\u{e9}\u{e0}\u{e7}\u{fc}\u{f6}\u{e4}\u{df}\u{f1}\u{bd}\u{b3}\u{221e}\u{2260}\u{2248}\u{2022}:"
    );
}
