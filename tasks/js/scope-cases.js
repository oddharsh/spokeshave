// Scope edge cases for tasks/js/scope.ts; each line shadows something.
var a = 1;
function f(a, b) { var a; return a + b; }
function g() { let a = 2; { let a = 3; a++; } return a; }
var h = function h2(n) { return n ? h2(n - 1) : h; };
var k = function a() { return a; };
try { a(); } catch (a) { a = 1; } finally { a; }
try { a(); } catch ({ message: a, stack = a }) { a; }
for (let i = 0; i < 3; i++) { let i = 5; i; }
for (var j = 0; j < 3; j++) { j; }
for (const [p, q = p] of r) { p + q; }
for (let key in o) { key; }
switch (a) { case 1: let s = 1; s; break; default: s; }
(function () { b = 1; return b; })();
x = (m, n = m, { o: p2, ...rest } = {}, ...more) => m + n + p2 + rest + more;
({ a, b: [c2, d2 = a] } = obj);
y = { a, f() { return a; }, async g() { return this.a; }, [a]: a };
function outer() { inner(); function inner() { return outer; } }
function shadow() { var shadow = 1; return shadow; }
z = function () { var z = 1; return z; };
w = (w) => w;
label = a => { const a2 = a; return () => a2; };
