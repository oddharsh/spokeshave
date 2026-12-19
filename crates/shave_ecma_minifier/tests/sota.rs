//! Tests for SOTA JS compression passes and their safety guards.

use shave_ecma_minifier::{Options, ProgramFacts, SourceKind, minify};

fn run_module(src: &str) -> String {
    let program = ProgramFacts::default();
    let opts = Options {
        kind: SourceKind::Module,
        toplevel: true,
        program: &program,
    };
    minify(src, &opts).expect("minifies")
}

#[test]
fn beta_reduces_single_return_expr_iifes() {
    let out = run_module(
        "function helper(x) { return x ? 'yes' : 'no'; } export function f(a) { return helper(a); }",
    );
    assert_eq!(out, "export function f(n){return n?'yes':'no'}");

    // 0-arg expression IIFE
    let out0 = run_module(
        "function getVal() { return Math.max(1, 2); } export function g() { return getVal(); }",
    );
    assert_eq!(out0, "export function g(){return Math.max(1,2)}");

    // Guard: never bind `this` when a method is passed as callee into an IIFE
    let out_guard = run_module(
        "export function h(obj) { return (function(fn) { return fn(); })(obj.m); }",
    );
    assert!(out_guard.contains("function("), "must not bind obj as this: {out_guard}");
}

#[test]
fn folds_logical_assignments_and_redundant_seq_tail() {
    let out = run_module(
        "export function f(a, b) { a || (a = b); return a; }",
    );
    assert_eq!(out, "export function f(n,r){return n||=r}");

    let out_and = run_module(
        "export function g(a, b) { if (a) a = b; return a; }",
    );
    assert_eq!(out_and, "export function g(n,r){return n&&=r}");
}

#[test]
fn merges_consecutive_if_jumps_and_unwraps_dead_else() {
    let out = run_module(
        "export function f(a, b) { if (!a) return; if (!b) return; console.log(a); }",
    );
    assert_eq!(out, "export function f(o,n){o&&n&&console.log(o)}");

    let out_else = run_module(
        "export function g(a, b, c) { if (a) { console.log(1); return b; } else { console.log(2); return c; } }",
    );
    assert!(!out_else.contains("else"), "dead else should unwrap: {out_else}");
}

#[test]
fn inlines_single_use_constant_container_in_runs_once() {
    let out = run_module(
        "export function f(n) { const map = { 0: 'a', 1: 'b' }; return 'x' + n + (map[n] || ''); }",
    );
    assert!(!out.contains("let "), "constant lookup object should inline: {out}");
    assert!(out.contains("{0:'a',1:'b'}[n]"), "expected inlined object literal: {out}");
}
