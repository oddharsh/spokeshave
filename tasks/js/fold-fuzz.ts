// A differential fuzzer for the compressor's statement folds. It generates
// small seeded functions out of `if`, `else`, loops, blocks, returns, `var`s
// and logged calls, minifies them with shave, then runs source and output under
// every truth assignment of the conditions (with an object as `this`) and compares the call logs and
// return values. The vm oracle sees one path per branch; this sees all 8.
//
// Control: the same programs with the first `&&` swapped for `||` in the
// output must disagree on most programs that have one.
//
//   cargo build --release -p shave_ecma_minifier --example minify_ecma
//   bun tasks/js/fold-fuzz.ts [programs=2000] [seed=1]

import { mkdtempSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import vm from "node:vm";

const total = Number(process.argv[2] ?? 2000);
let seed = Number(process.argv[3] ?? 1);
const random = () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = <T>(items: T[]): T => items[Math.floor(random() * items.length)]!;
let call = 0;
const f = () => `f(${call++})`;
const simple = () =>
  pick([
    () => `c${pick([0, 1, 2])}`,
    () => `!c${pick([0, 1, 2])}`,
    () =>
      `c${pick([0, 1, 2])}${pick(["===", "!==", "==", "!="])}${pick(["1", "null", "c0"])}`,
    () => `typeof c${pick([0, 1])}${pick(["===", "!=="])}"number"`,
    () => `c${pick([0, 1])}<${pick(["1", "c2"])}`,
  ])();
const cond = (): string =>
  pick([
    simple,
    () => `${simple()}&&${simple()}`,
    () => `${simple()}||${simple()}`,
    () => `!(${simple()}&&${simple()})`,
    () => `(${simple()}||${simple()})&&${simple()}`,
    () => `!!(${simple()}||${f()})`,
    () => `c${pick([0, 1, 2])}`,
    () => `!c${pick([0, 1, 2])}`,
    () => `${f()}&&c${pick([0, 1, 2])}`,
    () => `(${f()},c${pick([0, 1, 2])})`,
  ])();
const w = () => `w${pick([0, 1, 2])}`;
const literal = () => pick(["7", '"s"', "!0", "null", "-3"]);
// Single-use bindings for the inliner: literal and call initializers, calls to
// local functions, and a call from a scope whose parameter shadows a name the
// function reads.
// Constant strings for the joiner: both quotes, each quote inside the other,
// escaped quotes, and \\0 beside a digit (joined, that would be an octal escape).
const str = () =>
  pick([
    `"q"`,
    `'s'`,
    `"d\\"q"`,
    `'s\\'q'`,
    `'has"dq'`,
    `"has'sq"`,
    `"\\0"`,
    `"1"`,
    `"\\\\0"`,
    `"\\x41"`,
    `""`,
  ]);
const strings = () =>
  pick([
    () => `${str()}+${str()}`,
    () => `${str()}+${str()}+${str()}`,
    () => `${f()}+${str()}+${str()}`,
    () => `${str()}+(${str()}+${f()})`,
    () => `(${str()}+${f()})+${str()}`,
  ])();
const value = (): string =>
  pick([
    f,
    () => `(${cond()})`,
    () => `${pick([w(), "c1", "v0"])}==null?${f()}:${w()}`,
    () => `v0==null?${f()}:v0`,
    () => `v0*3+c1*${f()}`,
    () => `${cond()}?${f()}:${f()}`,
    () => `v${pick([0, 1])}`,
    w,
    strings,
    // Arrow bodies for the expression-body rewrite: a lone return, one that
    // folds into a sequence, an object literal, and a body that stays a block.
    () => `(()=>{return ${value()}})()`,
    () => `(()=>{${f()};return ${value()}})()`,
    () => `(()=>{return {k:${f()}}})().k`,
    () => `(()=>{if(${cond()})${f()};return ${value()}})()`,
    () => `f(${w()})`,
    () => `(()=>{if(${cond()})return;${f()};return ${w()}})()`,
    () => `g${pick([0, 1])}()`,
    () => `(function(c1){return g${pick([0, 1])}()+c1})(${f()})`,
    () => `(()=>${w()})()`,
    // Quoted keys for unquoting: names, a reserved word, `__proto__`, and keys
    // that must stay quoted. Escapes for writing raw: non-ASCII ones, an
    // escaped backslash before `u`, ASCII and separator escapes that stay.
    () =>
      `JSON.stringify(${pick([`{"k":${f()},"if":1,"$_9":2}`, `{"a-b":${f()},"0x":3,"1":4}`, `Object.getPrototypeOf({"__proto__":{z:${f()}}})`])})`,
    () =>
      `JSON.stringify(${pick([`"\\u00b7\\xe9"`, `"\\\\u00e9\\\\\\u00b7"`, `"\\x41\\u2028\\u00A0"`, `"\\u{e9}\\u00b7"`])}+${f()})`,
  ])();

// `continue` and `break` need a loop around them in the same function.
let loops = 0;
const inLoop = (body: () => string) => {
  loops++;
  const text = body();
  loops--;
  return text;
};
const inFunction = (body: () => string) => {
  const outer = loops;
  loops = 0;
  const text = body();
  loops = outer;
  return text;
};
// Every head ends by itself, so no program can hang.
const loop = (depth: number) => {
  const i = `i${call++}`;
  const body = inLoop(() => stmts(depth + 1));
  return pick([
    () => `for(var ${i}=0;${i}<3;${i}++){${body}}`,
    () => `var ${i}=0;for(;${i}++<2;){${body}}`,
    () => `var ${i};${i}=${f()}*0;for(;${i}<2;${i}++){${body}}`,
    () => `var ${i}=3;while(--${i}){${body}}`,
    () => `var ${i}=0;do{${body}}while(${i}++<2);`,
    () => `for(var ${i} of[c0,c1]){f(${i});${body}}`,
    () => `for(var ${i} in{a:1,b:2}){${body}}`,
    () => `var ${i}=0;for(;;){if(${i}++>2)break;${body}}`,
    () => `var ${i}="k"in{k:${f()}};for(;${i};${i}=!1){${body}}`,
    // A `var` in the body hoists through the `let`'s block, so the mangler
    // can't give it the `let`'s name.
    () => `let ${i}=0;for(;${i}<2;${i}++){l.push(()=>${i});${body}}`,
  ])();
};

// A single-use value read past other parts of a statement. The logged calls
// show evaluation order, and a move into a part that doesn't run, or past a
// name the value's initializer reassigns, loses or changes a log entry.
const readLater = (): string => {
  const n = call++;
  const [q, k, o] = [`q${n}`, `k${n}`, `o${n}`];
  const fn = `(a,b)=>(f(a),f(b),a)`;
  const init = pick([
    f,
    () => `(${k}=(a,b)=>(f(-1),b),${f()})`,
    () => `(${o}={m:(a)=>f(-2)},${f()})`,
    () => `(${o}.m=(a)=>f(-3),${f()})`,
    () => `${o}.m(${call++})`,
    cond,
  ])();
  const use = pick([
    () => `${k}(${q},${f()})`,
    () => `${k}(${f()},${q})`,
    () => `${k}(1,${q})`,
    () => `${k}(${o}.j,${q})`,
    () => `${k}(${o},${q})`,
    () => `${o}.m(${q})`,
    () => `k0?.(${q})`,
    () => `k0?.[${q}]`,
    () => `${k}?.(${q},2)`,
    () => `f([1,${q},${f()}].length)`,
    () => `f({a:1,b:${q},c:${f()}}.b)`,
    () => `f({[${f()}]:1,b:${q}}.b)`,
    () => `f("s"+${q})`,
    () => `f("s"+${o}.j+${q})`,
    () => `f(\`${"$"}{k0}${"$"}{${q}}\`)`,
    () => `f(1===${q})`,
    () => `f(c0===${q})`,
    () => `f(v0===${q})`,
    () => `f(c0?${q}:1)`,
    () => `f(c0&&${q})`,
    () => `${o}.z=${q};f(${o}.z)`,
    () => `${o}[${f()}]=${q}`,
    () => `v0=${q};f(v0)`,
    () => `v0+=${q};f(v0)`,
    () => `f((1,${q}))`,
    () => `f(!${q})`,
    () => `f(typeof ${q})`,
    () => `new ${o}.N(${q})`,
  ])();
  return `{var k0=null,${k}=${fn},${o}={m:(a)=>f(a),j:1,N:function(a){f(a)}};var ${q}=${init};${use};}`;
};

// A function read once as a value. Moved into a loop or a closure that runs
// twice, one function would become two, which `===` shows.
const functionValue = (): string => {
  const n = call++;
  const [h, a] = [`h${n}`, `a${n}`];
  const body = `f(this&&this.k);${f()};return ${w()}`;
  const make = pick([
    () => `function ${h}(){${body}}`,
    () => `var ${h}=function(){${body}};`,
    () => `var ${h}=()=>{${body}};`,
  ])();
  const use = pick([
    () => `${a}.push(${h});`,
    () => `for(var i${n}=0;i${n}<2;i${n}++)${a}.push(${h});`,
    () => `var i${n}=2;while(i${n}--){${a}.push(${h})}`,
    () => `var b${n}=()=>${a}.push(${h});b${n}();b${n}();`,
    () => `[1,2].forEach(()=>${a}.push(${h}));`,
    () => `if(${cond()})${a}.push(${h});else ${f()};`,
    () => `${a}.push({m:${h}}.m);`,
    () => `{${a}.push(${h})}`,
  ])();
  const order = pick([`${make}${use}`, `${make}${use}`, `${use}${make}`]);
  return `f(function(){var ${a}=[];${order}f(${a}.length);f(${a}[0]===${a}[1]);${a}[0]&&${a}[0].call({k:8});return 2}.call({k:7}));`;
};

// Constants the copier may repeat, read before and after their declaration,
// from closures and hoisted functions, and in arithmetic whose printing or
// rounding a copy could change.
const constants = (): string => {
  const n = call++;
  const [a, b, g, h] = [`n${n}`, `m${n}`, `r${n}`, `s${n}`];
  const number = () =>
    pick([
      "0",
      "-0",
      "1",
      "5",
      "-5",
      "12",
      "900",
      ".5",
      "-2.5",
      "1e3",
      "0x10",
      "9999",
      "123456",
    ]);
  const use = (): string =>
    pick([
      () => `${a}.toFixed(1)`,
      () => `${a}.x`,
      () => `(${a})**2`,
      () => `2**${a}`,
      () => `-${a}`,
      () => `c0-${a}`,
      () => `c0- -${a}`,
      () => `c0+${a}+${b}`,
      () => `"s"+${a}+${b}`,
      () => `1/(${a}*${b})`,
      () => `1/(${a}-${b})`,
      () => `${a}/${b}`,
      () => `${a}*${b}-${a}`,
      () => `(${a}+${b})/2`,
      () => `typeof ${a}`,
      () => `({${a}}).${a}`,
      () => `${a}?${b}:${f()}`,
      () => `(()=>${a}+${b})()`,
      () => `${g}()`,
      () => `${h}()`,
    ])();
  const log = () => `l.push(${use()});`;
  const parts = [
    `${pick(["var", "var", "let", "const"])} ${a}=${number()};`,
    `var ${b}=${number()};`,
    log(),
    log(),
    pick([
      () => "",
      () => `${b}=${number()};`,
      () => `${b}++;`,
      () => `if(c0)return l.join();`,
      log,
    ])(),
    pick([() => "", () => `for(var i${n}=0;i${n}<2;i${n}++){${log()}}`])(),
  ];
  // Mostly in order; sometimes a read comes first. A shuffle, since a sort
  // with a random comparator calls it a varying number of times, and the seed
  // then stops replaying the same programs.
  const body = [...parts];
  if (random() >= 0.6)
    for (let i = body.length - 1; i > 0; i--) {
      const j = Math.floor(random() * (i + 1));
      [body[i], body[j]] = [body[j]!, body[i]!];
    }
  const functions = `function ${g}(){return ${a}+${b}}function ${h}(){return ${pick([`${g}()`, a, `1/${b}`])}}`;
  return `f(function(){var l=[];${body.join("")}${functions}${log()}return l.join()}());`;
};

// Spellings: a `const` that's written (which throws) or isn't, built-ins
// called with `new` or without, one shadowed, and `typeof` against
// "undefined" for names that are and aren't declared.
const spellings = (): string => {
  const n = call++;
  const [a, b] = [`x${n}`, `y${n}`];
  return `{${pick([
    () =>
      `try{const ${a}=${f()};${pick(["", `${a}=2;`, `${a}++;`, `[${a}]=[3];`, `for(${a} of[1]);`])}f(${a})}catch(e){f(e.name)}`,
    () => `{const ${a}=${f()},${b}=()=>${a};f(${b}())}`,
    () => `for(const ${a} of[1,2])l.push(()=>${a});`,
    () =>
      `f(new ${pick(["Error", "TypeError", "RangeError", "Array"])}(${pick(["", "2", '"m"'])}) instanceof ${pick(["Error", "Array", "Object"])});`,
    () => `f(new Array(3).length);f(new Error("m").message);`,
    () => `{let Error=function(m){this.m=m;return 7};f(typeof new Error("q"))}`,
    () =>
      `f(typeof ${pick([a, "c0", "v0", "f", "nope"])}${pick(["!==", "===", "!=", "=="])}${pick(['"undefined"', "'undefined'", '"number"'])});var ${a};`,
  ])()}}`;
};

// Numbers written long, which the compressor respells, strings with escaped
// quotes, `new` with no arguments as a value, an object and a callee, and
// string keys in brackets, some of which can't become `.name`.
const num = () =>
  pick([
    "0.50",
    "5.",
    "1000",
    "1500000",
    "0.0001",
    "0.00015",
    "1e+21",
    "10e2",
    "1.5e-3",
    "0xff",
    "0xFFFF",
    "0b101",
    "0o17",
    "1_000_000",
    "1e3",
    "2.360",
    ".5",
    "0.0",
    "1e-7",
    "4.0e2",
    "123456789012345678901234567890",
    "0x20000000000001",
    "9007199254740993",
  ]);
const printing = (): string =>
  `{${pick([
    () => `f(${num()});`,
    () => `f(-${num()});`,
    () => `f((${num()}).toFixed(2));`,
    () => `f(${num()}["toString"](36));`,
    () => `f(1-${num()});`,
    () =>
      `f(${pick([`"<p class=\\"a\\">"`, `'it\\'s'`, `'\\"\\"'`, `"\\\\\\""`, `"a\\"b'c'"`, `"\\n\\""`, `'mix\\'"'`])});`,
    () =>
      `{var Q=function(){this.v=f(1)};f(new Q().v);f((new Q).v);f(new Q instanceof Q);f([new Q][0].v)}`,
    () =>
      `f(new Date(0).getTime());f(typeof new Object);f(new Array().length);`,
    () => `f(new (function(){this.v=3})().v);`,
    () => `{var t=1;f(t==="1","1"!==t,typeof t==="number",typeof t!=="1")}`,
    () =>
      `{var o={catch:f(1),x:2,$:3,a1:4,"1a":5,"a-b":6,"\\x61":7,"é":8};f(o["catch"]);f(o['x']);o["x"]=f(2);f(o.x);f(o?.["$"]);f(o["a1"]);f(o["1a"]);f(o["a-b"]);f(o["\\x61"]);f(o["é"])}`,
  ])()}}`;

function stmt(depth: number): string {
  const options = [
    () => `${f()};`,
    () => `${f()},${f()};`,
    () => `var v${pick([0, 1])}=${f()};`,
    () => `var ${w()}=${pick([literal, f, () => `${f()}+${w()}`])()};`,
    () => `${w()}=${f()};`,
    () => `f(${value()});`,
    () => `return ${value()};`,
    () => `return;`,
    // No directive once a statement precedes it, even one that folds away.
    () => `"use strict";`,
    () =>
      `f(function(){var u${call++}=0;"use strict";for(;;){w0=${f()};break}return typeof w0}());`,
    () => `;`,
  ];
  if (loops > 0)
    options.push(
      () => "continue;",
      () => `if(${cond()})continue;`,
      () => `if(${cond()}){${f()};continue}`,
      () => `if(${cond()})break;`,
    );
  if (depth === 0) {
    // Hoisted, so a call can run before a `var` it reads; g2 calls only itself.
    options.push(
      () =>
        `function g${pick([0, 1])}(){f(${call++});return ${pick([w, () => `c${pick([0, 1, 2])}`, literal])()}}`,
      () => `function g2(){if(c0)return 0;return g2()}`,
      // A `let` after an early exit, read by a closure written before it: the
      // exit must not move it into a block.
      () => {
        const n = call++;
        return `var g9=()=>typeof u${n};if(${cond()})return;let u${n}=${f()};f(g9());`;
      },
    );
  }
  if (depth < 3) {
    options.push(
      () => `{${loop(depth)}}`,
      readLater,
      functionValue,
      constants,
      constants,
      spellings,
      printing,
      () => `(function(){${inFunction(readLater)}})();`,
      // Directly in a function body, where its list is the body's own.
      () => `f(function(){${inFunction(readLater).slice(1, -1)}return 1}());`,
      () => `if(${cond()}){if(${cond()})${stmt(depth + 1)}}`,
      () => `if(${cond()}){${stmts(depth + 1)}return}`,
      () => `if(${cond()})return;`,
      () => `if(${cond()})${stmt(depth + 1)}`,
      () => `if(${cond()})${stmt(depth + 1)}else ${stmt(depth + 1)}`,
      () => `{${stmts(depth + 1)}}`,
      () => `if(${cond()}){${stmts(depth + 1)}}else{${stmts(depth + 1)}}`,
      // IIFEs for the flattener: early exits, a `this` read (p runs with an
      // object as `this`), a name that collides with the caller's, and a call
      // inside a sequence.
      () => `(function(){${inFunction(() => stmts(depth + 1))}})();`,
      () => `(()=>{${inFunction(() => stmts(depth + 1))}})();`,
      () =>
        `(function(){f(this&&this.k);${inFunction(() => stmts(depth + 1))}})();`,
      () => `(function(){var v0=${f()};f(v0)})();`,
      () => {
        // The flattener guards early exits; a `let` after one must stop it.
        const n = call++;
        return `(function(){var g8=()=>typeof u${n};if(${cond()})return;let u${n}=${f()};f(g8())})();`;
      },
      () =>
        `${f()},(function(){${inFunction(() => stmts(depth + 1))}})(),${f()};`,
    );
  }
  return pick(options)();
}
const stmts = (depth: number) =>
  Array.from({ length: 1 + Math.floor(random() * 4) }, () => stmt(depth)).join(
    "",
  );

const programs = Array.from(
  { length: total },
  () =>
    `function p(c0,c1,c2){${pick(["", '"use"+" strict";', '"use strict";'])}var l=[];var v0=-1,v1=-2;${stmts(0)}${stmts(0)}}`,
);
const dir = mkdtempSync(join(tmpdir(), "shave-fold-fuzz-"));
const binary = join(
  import.meta.dir,
  "../../target/release/examples/minify_ecma",
);

function minifyAll(sources: string[]): string[] {
  // One file per program keeps each output separable; the binary is fast.
  return sources.map((source, i) => {
    const path = join(dir, `${i % 64}.js`);
    writeFileSync(path, source);
    const out = Bun.spawnSync([binary, path, "script"]);
    if (out.exitCode !== 0)
      throw new Error(`program ${i}: ${out.stderr}\n${source}`);
    return out.stdout.toString();
  });
}

function trace(code: string): string {
  const log: unknown[] = [];
  const context = vm.createContext({ f: (k: number) => (log.push(k), k), log });
  try {
    vm.runInContext(code, context);
  } catch (error) {
    return `!compile ${(error as Error).name}`;
  }
  for (let mask = 0; mask < 8; mask++) {
    log.push(`|${mask}:`);
    try {
      log.push(
        `=${vm.runInContext(`p.call({k:9},${mask & 1},${(mask >> 1) & 1},${(mask >> 2) & 1})`, context)}`,
      );
    } catch (error) {
      log.push(`!${(error as Error).name}`);
    }
  }
  return log.join(" ");
}

const outputs = minifyAll(programs);
let failed = 0;
let caught = 0;
let tried = 0;
for (let i = 0; i < total; i++) {
  const want = trace(programs[i]!);
  if (trace(outputs[i]!) !== want) {
    if (failed++ < 5)
      console.log(
        `FAIL program ${i}\n  source ${programs[i]}\n  output ${outputs[i]}`,
      );
  }
  const planted = outputs[i]!.replace("&&", "||");
  if (planted !== outputs[i]) {
    tried++;
    if (trace(planted) !== want) caught++;
  }
}
const before = programs.reduce((n, p) => n + p.length, 0);
const after = outputs.reduce((n, p) => n + p.length, 0);
console.log(
  `${failed}/${total} programs differ; ${before} -> ${after} B; planted && to || caught ${caught}/${tried}`,
);
process.exit(failed === 0 ? 0 : 1);
