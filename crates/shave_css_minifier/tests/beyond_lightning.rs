//! `Options::sota()` turns on the folds Lightning CSS can't make. Each one
//! rewrites only when the result means the same thing.

use shave_css_minifier::{Options, minify};

fn sota(source: &str) -> String {
    minify(source, &Options::sota()).unwrap()
}

#[test]
fn folds_still_rewrite() {
    // First `0%` and last `100%` stops are the defaults.
    assert_eq!(
        sota(".a{background:linear-gradient(red 0%,blue 100%)}"),
        ".a{background:linear-gradient(red,blue)}"
    );
    assert_eq!(
        sota(".a{background:linear-gradient(90deg,red 0%,blue 100%)}"),
        ".a{background:linear-gradient(90deg,red,blue)}"
    );
    // `180deg` drops from a var()-free gradient even when the declaration has a var().
    assert_eq!(
        sota(".a{background:linear-gradient(180deg,red,blue),var(--x)}"),
        ".a{background:linear-gradient(red,blue),var(--x)}"
    );
}

#[test]
fn folds_that_would_change_meaning_stay() {
    // An oklch stop interpolates the gradient in Oklab; `#000` would move it to sRGB.
    assert_eq!(
        sota(".a{background:linear-gradient(oklch(0% 0 0),#808080)}"),
        ".a{background:linear-gradient(oklch(0% 0 0),#808080)}"
    );
    assert_eq!(
        sota(".a{color:oklch(100% 0 0)}"),
        ".a{color:oklch(100% 0 0)}"
    );
    // `--c: red, green` puts green at 0%; without the `0%` it lands at 50%.
    assert_eq!(
        sota(".a{background:linear-gradient(var(--c) 0%,blue)}"),
        ".a{background:linear-gradient(var(--c) 0%,blue)}"
    );
    assert_eq!(
        sota(".a{background:linear-gradient(red,var(--c) 100%)}"),
        ".a{background:linear-gradient(red,var(--c) 100%)}"
    );
    // `--x` can expand to a direction, which makes `180deg` invalid beside it.
    assert_eq!(
        sota(".a{background:linear-gradient(180deg,var(--x))}"),
        ".a{background:linear-gradient(180deg,var(--x))}"
    );
}

#[test]
fn default_mode_leaves_stops() {
    assert_eq!(
        minify(
            ".a{background:linear-gradient(red 0%,blue 100%)}",
            &Options::default()
        )
        .unwrap(),
        ".a{background:linear-gradient(red 0%,blue 100%)}"
    );
}
