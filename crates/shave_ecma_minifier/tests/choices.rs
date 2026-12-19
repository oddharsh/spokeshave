//! Each pick variant turns off the one pass it names and leaves the others on.

use shave_ecma_minifier::{Options, ProgramFacts, SourceKind, compress::Choices, minify};

fn run(source: &str, variant: u8) -> String {
    let program = ProgramFacts::default();
    let choices = Choices::from_variant(variant).expect("a known variant");
    minify(source, &Options { kind: SourceKind::Script, toplevel: false, program: &program, choices }).expect("the source is in the dialect")
}

/// What `source` prints as under variants 0, 1, 2, 4 and 8.
fn outputs(source: &str) -> [String; 5] {
    [0, 1, 2, 4, 8].map(|variant| run(source, variant))
}

#[test]
fn variants_number_the_choices() {
    assert_eq!(Choices::from_variant(0), Some(Choices::default()));
    let all = Choices { keep_declaration_order: true, keep_functions: true, keep_exits: true, keep_const: true };
    assert_eq!(Choices::from_variant(15), Some(all));
    assert_eq!(Choices::from_variant(16), None);
}

#[test]
fn keep_declaration_order_leaves_a_function_first() {
    let moved = "x(function(){n(1),n(2);function n(n){h(n)}});";
    let [default, order, functions, exits, constant] = outputs("x(function(){function g(n){h(n)}g(1);g(2)})");
    assert_eq!(default, moved);
    assert_eq!(order, "x(function(){function n(n){h(n)}n(1),n(2)});");
    assert_eq!([functions, exits, constant], [moved; 3]);
}

#[test]
fn keep_functions_leaves_a_function_called_once_declared() {
    let inlined = "x(function(){(function(n){h(n)}(1),h(2),window.k=function(){h(3)})});";
    let [default, order, functions, exits, constant] = outputs("x(function(){function g(n){h(n)}g(1);h(2);function k(){h(3)}window.k=k})");
    assert_eq!(default, inlined);
    assert_eq!(functions, "x(function(){n(1),h(2),window.k=i;function n(n){h(n)}function i(){h(3)}});");
    assert_eq!([order, exits, constant], [inlined; 3]);
}

#[test]
fn keep_exits_leaves_an_early_return() {
    let wrapped = "x(function(n){n||(h(1),h(2))});";
    let [default, order, functions, exits, constant] = outputs("x(function(a){if(a)return;h(1);h(2)})");
    assert_eq!(default, wrapped);
    assert_eq!(exits, "x(function(n){if(n)return;h(1),h(2)});");
    assert_eq!([order, functions, constant], [wrapped; 3]);
}

#[test]
fn keep_const_leaves_const() {
    let respelled = "x(function(){let n=[1];h(n,n)});";
    let [default, order, functions, exits, constant] = outputs("x(function(){const a=[1];h(a,a)})");
    assert_eq!(default, respelled);
    assert_eq!(constant, "x(function(){const n=[1];h(n,n)});");
    assert_eq!([order, functions, exits], [respelled; 3]);
}
