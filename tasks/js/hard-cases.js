// Printer edge cases the corpus may not reach; tasks/js/roundtrip.ts runs
// them through the same acorn comparison as the corpus.
a = (b, c);
f((a, b), c);
x = a ?? (b || c);
x = (a ?? b) || c;
x = (a && b) ?? c;
x = (-a) ** b;
x = a ** b ** c;
x = (a ** b) ** c;
x = a - -b;
x = a + +b;
x = a - --b;
x = a++ + b;
x = a / /re/g.source;
x = 1..toString() + 1.5.toFixed() + (1).x + 0x10.y + 1e3.z;
({ a } = b);
({}).toString();
(function () {})();
(async function () {})();
(() => ({}))();
x = () => ({ a: 1 }).a;
x = () => (a, b);
x = async (a) => a;
x = async a => await a;
x = (a) => (b) => c;
new (f())();
new (a.b())();
new a.b.c();
new (a().b)();
x = new a()();
x = (new a).b;
x = (a?.b).c;
x = a?.b.c;
x = a?.[b]?.(c);
x = (a, b) ? c : d;
x = a ? (b, c) : d;
x = (a ? b : c) ? d : e;
x = a ? b : c ? d : e;
x = (a = b) ? c : d;
for (var i = ("a" in b); i; ) ;
for (x = (a in b); ; ) break;
for (var k in o) ;
for (const [a, b] of c) ;
if (a) { if (b) c(); } else d();
if (a) b(); else if (c) d(); else e();
x = typeof (a + b);
x = !(a instanceof b);
x = void 0 in a;
x = (a, b).c;
x = `a${b}c${`d${e}`}`;
x = tag`a${b}`;
x = { "a-b": 1, 2: 3, [c]: 4, d, ...e, f() {}, async g() {} };
x = [, a, , b, ,];
let { p = 1, q: [r] = [], ...s } = t;
function f2(a = 1, { b } = {}, ...c) { return; }
do x++; while (x < 3);
switch (a) { case 1: b(); break; default: }
try { a(); } catch { b(); } finally { c(); }
try { a(); } catch ({ message }) {}
x = delete a.b, void a, typeof a;
x = -(-a);
x = +(+a);
x = !(!a);
// Statement ends: the printer defers each `;` and drops it before `}`, so it
// must still appear before `else`, `while` and the next statement, and an
// empty body keeps its own.
if (a); else b();
if (a) b(); else c();
for (;;);
while (a);
do a(); while (b);
do; while (a);
function h() { if (a) return; b(); }
{ a(); }
x = () => { a(); };
switch (a) { case 1: b(); case 2: }
x = `t${(() => { c(); })()}`;
a(); `t`;
function emptyIf() { if (a); }
x = () => { while (a); };
