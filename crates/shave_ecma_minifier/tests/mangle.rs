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

#[test]
fn native_allocation_replays_and_rejects_capture() {
    use shave_ecma_minifier::Checked;
    let source = "function kept(first,second){return [first,second,external]}";
    let parse = || Checked::parse(source.to_owned(), SourceKind::Script).unwrap();
    let mut trace = Vec::new();
    let code = parse().emit(7, Default::default(), None, Some(&mut trace)).unwrap();
    let names: Vec<_> = trace.iter().map(|(name, _)| name.clone()).collect();
    let replay = |names: &[String]| parse().emit(0, Default::default(), Some(names), None);
    assert_eq!(replay(&names).unwrap(), code);
    assert_eq!(replay(&["".into(), "q".into(), "r".into()]).unwrap(), "function kept(q,r){return[q,r,external]}");
    for bad in ["r", "kept", "external", "let", "eval", "0x", "a()", ""] {
        assert!(replay(&["".into(), bad.into(), "r".into()]).is_err(), "{bad:?}");
    }
    assert!(replay(&names[1..]).is_err());
    assert!(replay(&["x".into(), "q".into(), "r".into()]).is_err());
}

#[test]
fn compacts_matching_exits_and_preserves_observable_catches() {
    use shave_ecma_minifier::{Checked, compress::Choices};
    let run = |body: &str| {
        Checked::parse(format!("function f(){{{body}}}"), SourceKind::Script)
            .unwrap()
            .emit(0, Choices { compact_guards: true, keep_exits: true, ..Default::default() }, None, None)
            .unwrap()
    };
    assert_eq!(run("if(a())return;if(b())return;c()"), "function f(){if(a()||b())return;c()}");
    assert!(run("try{a()}catch(unused){b()}").contains("catch{"));
    assert!(run("try{a()}catch(error){b(error)}").contains("catch("));
    assert!(run("try{a()}catch({message}){b()}").contains("catch({"));
}

fn compact(source: &str) -> String {
    use shave_ecma_minifier::{Checked, compress::Choices};
    Checked::parse(source.to_owned(), SourceKind::Script)
        .unwrap()
        .emit(
            0,
            Choices {
                compact_expressions: true,
                ..Default::default()
            },
            None,
            None,
        )
        .unwrap()
}

#[test]
fn template_boundaries_keep_escapes_and_coercion_order() {
    assert_eq!(compact("f(`a${x()}`+`b${y()}`)"), "f(`a${x()}b${y()}`);");
    for s in [r"f(`$`+`{x}`)", r"f(`\0`+`1`)", "f(x+`a`+`${y()}`)", "f(tag`a`+`b`)"] {
        assert_eq!(compact(s), format!("{s};"));
    }
    assert_eq!(compact("f(typeof x==='string',x==='s')"), "f(typeof x=='string',x==='s');");
}

#[test]
fn immediate_calls_preserve_receivers_and_missing_parameter_semantics() {
    assert_eq!(compact("f((()=>new Set(xs))())"), "f(new Set(xs));");
    assert_eq!(compact("f((x=>x?g(x):undefined)())"), "f((()=>void 0)());");
    for s in [
        "f((x=>x?g(x):undefined)(...xs))",
        "f(((x=h())=>x?g(x):undefined)())",
        "f((x=>{x=h();return x?g(x):undefined})())",
    ] {
        assert!(compact(s).contains("?g("));
    }
    assert!(compact("f((function(){return this})())").contains("function()"));
    assert!(compact("f((()=>obj.method)()())").contains("=>obj.method"));
    assert!(compact("f((async()=>new Set(xs))())").contains("async"));
}

#[test]
fn dictionary_spelling_keeps_directives_and_literal_text() {
    use shave_ecma_minifier::{Checked, compress::Choices};
    let source = r#""use strict";f("hello","${x}","a`b","a\nb",{"not-a-key":"ok"});function keep(){return "yes"}"#;
    let emit = |first| {
        Checked::parse(source.to_owned(), SourceKind::Script).unwrap().emit(
            0,
            Choices { template_strings: true, functions_first: first, ..Default::default() },
            None, None,
        ).unwrap()
    };
    for first in [true, false] {
        let code = emit(first);
        assert!(code.starts_with(r#""use strict";"#), "{code}");
        assert!(code.contains(r#"f(`hello`,"${x}","a`b","a\nb",{"not-a-key":`ok`})"#), "{code}");
        assert_eq!(code.find("function keep").unwrap() < code.find("f(").unwrap(), first);
        Checked::parse(code, SourceKind::Script).unwrap();
    }
}

#[test]
fn literal_first_respects_shadowing_and_evaluation_order() {
    use shave_ecma_minifier::{Checked, compress::Choices};
    let emit = |source: &str| {
        Checked::parse(source.to_owned(), SourceKind::Script).unwrap().emit(
            0,
            Choices { literal_first: true, ..Default::default() },
            None, None,
        ).unwrap()
    };
    assert_eq!(
        emit(r#"f(read()===null,value!="abc",x===undefined,read()<3,left()==right())"#),
        r#"f(null===read(),"abc"!=value,void 0===x,read()<3,left()==right());"#,
    );
    let shadow = emit("function kept(undefined){return x===undefined}");
    assert!(shadow.contains("return x===") && !shadow.contains("void 0"), "{shadow}");
}
