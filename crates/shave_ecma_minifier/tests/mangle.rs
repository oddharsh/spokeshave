use shave_ecma_minifier::{Options, ProgramFacts, SourceKind, minify};

fn script(source: &str) -> String {
    let program = ProgramFacts::default();
    minify(source, &Options { kind: SourceKind::Script, toplevel: false, program: &program }).expect("the source is in the dialect")
}

/// A `var` written in a block that holds a `let` hoists through that block, so
/// it can't take the `let`'s name there: `{let t;var t}` doesn't parse.
#[test]
fn var_never_takes_the_name_of_a_let_it_hoists_through() {
    assert_eq!(
        script("function p(c){var l=[];{let a=0;for(;a<2;a++){l.push(()=>a);var b=c(a)}}return l.length+b}f=p;"),
        "f=p;function p(r){var n=[];{let e=0;for(;e<2;e++){n.push(()=>e);var t=r(e)}}return n.length+t}",
    );
}

/// Where no `let` stands between them, a `var` still shares a name with a
/// binding in a sibling scope.
#[test]
fn var_still_shares_a_name_across_sibling_scopes() {
    assert_eq!(
        script("function p(c){{let a=c(1);c(a);c(a)}{var b=c(2);c(b);c(b)}}f=p;"),
        "f=p;function p(n){{let t=n(1);n(t),n(t)}var t=n(2);n(t),n(t)}",
    );
}

#[test]
fn checked_trees_replay_seeded_names_without_touching_globals() {
    use shave_ecma_minifier::Checked;
    let source = "function f(first,second,third){window.result=[first,second,third,external]}";
    let run = |seed| {
        let checked = Checked::parse(source.to_owned(), SourceKind::Script).unwrap();
        assert!(checked.facts().global_writes.contains("result"));
        checked.finish(&ProgramFacts::default(), seed)
    };
    assert_eq!(run(0), script(source));
    let variants = (0..16).map(run).collect::<std::collections::HashSet<_>>();
    assert!(variants.len() > 1);
    for code in variants {
        assert!(code.starts_with("function f("));
        let params = code.split_once('(').unwrap().1.split_once(')').unwrap().0;
        assert!(code.contains(&format!("window.result=[{params},external]")));
    }
    assert!(Checked::parse("eval('x')".to_owned(), SourceKind::Script).is_err());
}
