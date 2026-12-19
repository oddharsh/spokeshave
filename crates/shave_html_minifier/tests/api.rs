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
fn sota_extras_handles_json_style_attr_and_input_text() {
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
        "<!doctype html><html><title>t</title><p style=color:red;>hi</p><input name=q><script type=application/ld+json>{\"a\":1}</script>"
    );
    assert_eq!(
        *seen.borrow(),
        vec![
            (InlineKind::StyleAttr, "color: red;".to_owned()),
            (InlineKind::Json, "{ \"a\": 1 }".to_owned()),
        ]
    );
}
