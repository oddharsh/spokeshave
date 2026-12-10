//! Literal cases, each expected value computed by the site's
//! tools/lib/mangle-custom-properties.ts on 2026-12-07. tasks/names/diff.ts is
//! the broad check (the real tree, seeded subsets, synthetic trees); these pin
//! the behaviors a reader would want to see written down.

use rustc_hash::FxHashSet;
use shave_names::File;
use shave_names::custom_properties::{fnv1a, rename, short};

fn tree(files: &[(&str, &str)]) -> Vec<File> {
    files.iter().map(|(rel, text)| File { rel: (*rel).to_owned(), text: (*text).to_owned() }).collect()
}

fn shell(rels: &[&str]) -> FxHashSet<String> {
    rels.iter().map(|r| (*r).to_owned()).collect()
}

#[test]
fn short_names_run_one_then_two_then_three_characters() {
    assert_eq!(short(0), "--a");
    assert_eq!(short(35), "--9");
    assert_eq!(short(36), "--aa");
    assert_eq!(short(36 + 1295), "--99");
    assert_eq!(short(36 + 1296), "--aaa");
}

#[test]
fn fnv1a_matches_the_ts_over_utf16() {
    assert_eq!(fnv1a("--page-gap"), 3_056_521_101);
    assert_eq!(fnv1a("--hue-luna"), 978_865_796);
    // A non-BMP character is two UTF-16 units, as charCodeAt sees it.
    assert_eq!(fnv1a("--é😀"), 2_926_734_407);
}

const LUNA: &str = ":root{--surface-window:#fff;--ink:#000;--unused-token:1px}a{color:var(--ink);background:var(--surface-window)}b{color:var(--ink)}";
const PAGE: &str = ".p{--page-gap:4px;margin:var(--page-gap);color:var(--ink)}.tab--active:hover{x:1}@container style(--flag: on){.q{y:2}}";
const WORKER: &str = "const css = `.w{padding:var(--page-gap)}`; el.style.setProperty(\"--x\", \"1\");";

#[test]
fn renames_in_two_tiers_prunes_and_keeps_reserved_and_queried_names() {
    let files = tree(&[("public/luna.css", LUNA), ("public/page.css", PAGE), ("src/worker/page.ts", WORKER)]);
    let renamed = rename(files, &shell(&["public/luna.css"]), 0).expect("rename");

    assert_eq!(renamed.dropped, ["--unused-token"]);
    let map: Vec<(&str, &str)> = renamed.map.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    // Tier 1: luna.css's names by their uses in the shell. Tier 2: hashed.
    assert_eq!(map, [("--ink", "--a"), ("--surface-window", "--b"), ("--page-gap", "--17")]);
    let texts: Vec<&str> = renamed.files.iter().map(|f| f.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            ":root{--b:#fff;--a:#000}a{color:var(--a);background:var(--b)}b{color:var(--a)}",
            // `--flag` is only queried, so it dangles and keeps its name. The
            // BEM class `.tab--active` defines nothing and stays as written.
            ".p{--17:4px;margin:var(--17);color:var(--a)}.tab--active:hover{x:1}@container style(--flag: on){.q{y:2}}",
            "const css = `.w{padding:var(--17)}`; el.style.setProperty(\"--x\", \"1\");",
        ]
    );
}

#[test]
fn a_property_sharing_a_bem_modifiers_name_renames_only_the_property() {
    // The site's gotcha 135: without the token boundary, `.tab--active` and
    // the markup's class became `--a` along with the property.
    let files = tree(&[("public/a.css", ":root{--active:1}.p{color:var(--active)}.tab--active{x:1}"), ("public/a.html", "<b class=\"tab--active\">")]);
    let renamed = rename(files, &shell(&["public/a.css"]), 0).expect("rename");
    let map: Vec<(&str, &str)> = renamed.map.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    assert_eq!(map, [("--active", "--a")]);
    let texts: Vec<&str> = renamed.files.iter().map(|f| f.text.as_str()).collect();
    assert_eq!(texts, [":root{--a:1}.p{color:var(--a)}.tab--active{x:1}", "<b class=\"tab--active\">"]);
}

#[test]
fn refuses_a_property_name_built_at_runtime() {
    let dynamic = tree(&[("public/luna.css", LUNA), ("public/a.js", "el.style.setProperty(name, 1)")]);
    let errors = rename(dynamic, &shell(&[]), 0).expect_err("dynamic setProperty");
    assert_eq!(errors.len(), 1);
    assert!(errors[0].message.starts_with("public/a.js: a custom property name is built at runtime"), "{}", errors[0].message);

    let template = tree(&[("public/luna.css", LUNA), ("public/b.js", "s = `var(--f-${fmt})`")]);
    assert!(rename(template, &shell(&[]), 0).is_err());

    // A literal, with or without a quote style, passes.
    let literal = tree(&[("public/luna.css", LUNA), ("public/c.js", "el.style.setProperty('--x', 1); getPropertyValue(\"--y\")")]);
    assert!(rename(literal, &shell(&[]), 0).is_ok());
}

#[test]
fn refuses_below_the_floor() {
    let files = tree(&[("public/luna.css", LUNA)]);
    let errors = rename(files.clone(), &shell(&["public/luna.css"]), 3).expect_err("2 renames is under 3");
    assert_eq!(errors[0].message, "only 2 custom properties renamed, expected at least 3");
    assert_eq!(rename(files, &shell(&["public/luna.css"]), 2).expect("2 renames meets 2").map.len(), 2);
}
