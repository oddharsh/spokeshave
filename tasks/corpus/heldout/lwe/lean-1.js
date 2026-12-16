
/* Demo 1 — the vacuous spec. Nat subtraction truncates at zero. */
(function () {
  var root = document.getElementById("demo-spec"); if (!root) return;
  var bal = document.getElementById("sp-bal"), amt = document.getElementById("sp-amt");
  function draw() {
    var b = +bal.value, a = +amt.value, res = Math.max(0, b - a), over = a > b;
    document.getElementById("sp-bal-v").textContent = b;
    document.getElementById("sp-amt-v").textContent = a;
    document.getElementById("sp-tape").innerHTML =
      "withdraw " + b + " " + a + "  =  " + b + " - " + a + "  =  <span class=\"hi\">" + res + "</span>";

    var v1 = document.getElementById("sp-v1"), w1 = document.getElementById("sp-w1");
    v1.className = "v ok";
    v1.textContent = "PROVEN ✓  0 ≤ " + res;
    w1.textContent = over
      ? "still green. still true. still saying nothing."
      : "true here, and true for every Nat that has ever existed.";

    var v2 = document.getElementById("sp-v2"), w2 = document.getElementById("sp-w2");
    v2.className = "v " + (over ? "no" : "ok");
    v2.textContent = over
      ? "✗  " + res + " + " + a + " = " + (res + a) + ", not " + b
      : "holds here ✓  " + res + " + " + a + " = " + b;
    w2.textContent = over
      ? "needs the precondition amt ≤ bal, which is the require() you forgot."
      : "true for this input, but the theorem claims every input.";

    document.getElementById("sp-void").innerHTML = over
      ? "Paid out <b>" + a + "</b>, balance fell by only <b>" + b + "</b>. <b>" + (a - b) + " tokens minted from nothing</b>, and the left-hand invariant never blinked."
      : "Books balance. Now drag <b>withdraw</b> past <b>balance</b>.";
  }
  bal.addEventListener("input", draw); amt.addEventListener("input", draw);
  draw();
})();

/* Demo 2 — the toy verified compiler, ported from Compiler.lean.
   Nat subtraction truncates, same as Lean, which is why swapping breaks. */
(function () {
  var root = document.getElementById("demo-compile"); if (!root) return;
  var ENV = { x: 6, y: 4 };
  var C = function (n) { return { k: "const", n: n }; },
      V = function (x) { return { k: "var", x: x }; },
      P = function (a, b) { return { k: "plus", a: a, b: b }; },
      M = function (a, b) { return { k: "minus", a: a, b: b }; },
      T = function (a, b) { return { k: "times", a: a, b: b }; };

  var PRESETS = [
    { lab: "3 * 4 + x",   e: P(T(C(3), C(4)), V("x")) },
    { lab: "10 - 3",      e: M(C(10), C(3)) },
    { lab: "(x + 2) - y", e: M(P(V("x"), C(2)), V("y")) },
    { lab: "2 * (7 - 3)", e: T(C(2), M(C(7), C(3))) }
  ];
  var pick = 0, fold = false, swap = false;

  function evalE(e) {
    switch (e.k) {
      case "const": return e.n;
      case "var":   return ENV[e.x];
      case "plus":  return evalE(e.a) + evalE(e.b);
      case "minus": return Math.max(0, evalE(e.a) - evalE(e.b)); /* Nat truncates */
      case "times": return evalE(e.a) * evalE(e.b);
    }
  }
  function show(e) {
    switch (e.k) {
      case "const": return String(e.n);
      case "var":   return e.x;
      case "plus":  return "(" + show(e.a) + " + " + show(e.b) + ")";
      case "minus": return "(" + show(e.a) + " - " + show(e.b) + ")";
      case "times": return "(" + show(e.a) + " * " + show(e.b) + ")";
    }
  }
  var OP = { plus: "add", minus: "sub", times: "mul" };
  function compile(e, sw) {
    if (e.k === "const") return ["push " + e.n];
    if (e.k === "var")   return ["load " + e.x];
    var l = compile(e.a, sw), r = compile(e.b, sw);
    return (sw ? r.concat(l) : l.concat(r)).concat([OP[e.k]]);
  }
  function foldE(e) {
    if (e.k === "const" || e.k === "var") return e;
    var a = foldE(e.a), b = foldE(e.b);
    if (a.k === "const" && b.k === "const") {
      if (e.k === "plus")  return C(a.n + b.n);
      if (e.k === "minus") return C(Math.max(0, a.n - b.n));
      if (e.k === "times") return C(a.n * b.n);
    }
    return { k: e.k, a: a, b: b };
  }
  function run(prog) {
    var s = [];
    for (var i = 0; i < prog.length; i++) {
      var ins = prog[i];
      if (ins.indexOf("push ") === 0) s.push(+ins.slice(5));
      else if (ins.indexOf("load ") === 0) s.push(ENV[ins.slice(5)]);
      else {
        var a = s.pop(), b = s.pop();
        if (ins === "add") s.push(b + a);
        else if (ins === "sub") s.push(Math.max(0, b - a));
        else s.push(b * a);
      }
    }
    return s;
  }
  function hasMinus(e) {
    if (e.k === "const" || e.k === "var") return false;
    return e.k === "minus" || hasMinus(e.a) || hasMinus(e.b);
  }

  var bar = document.getElementById("cc-exprs");
  PRESETS.forEach(function (p, i) {
    var b = document.createElement("button");
    b.className = "xp-button compact"; b.textContent = p.lab; b.dataset.i = i;
    bar.appendChild(b);
  });
  bar.addEventListener("click", function (ev) {
    var b = ev.target.closest("button"); if (!b) return;
    pick = +b.dataset.i; draw();
  });
  document.getElementById("cc-fold").addEventListener("click", function () { fold = !fold; draw(); });
  document.getElementById("cc-swap").addEventListener("click", function () { swap = !swap; draw(); });

  function draw() {
    Array.prototype.forEach.call(bar.children, function (b, i) {
      b.setAttribute("aria-pressed", String(i === pick));
    });
    document.getElementById("cc-fold").setAttribute("aria-pressed", String(fold));
    document.getElementById("cc-swap").setAttribute("aria-pressed", String(swap));

    var src = PRESETS[pick].e, want = evalE(src);
    var target = fold ? foldE(src) : src;
    var prog = compile(target, swap), got = run(prog);
    var agree = got.length === 1 && got[0] === want;

    document.getElementById("cc-src").textContent =
      show(src) + "\nwith x = 6, y = 4";
    document.getElementById("cc-src-r").textContent = "eval = " + want;

    document.getElementById("cc-h2").innerHTML =
      "compiled &middot; <span class=\"mono\">" + prog.length + " instructions</span>";
    document.getElementById("cc-asm").textContent = prog.join("\n");
    var r2 = document.getElementById("cc-asm-r");
    r2.className = "res " + (agree ? "ok" : "no");
    r2.textContent = "run = [" + got.join(", ") + "]" + (agree ? "  ✓ matches" : "  ✗ WRONG");
    document.getElementById("cc-p2").classList.toggle("bad", !agree);

    /* The theorem status is a property of the COMPILER, not of this expression. */
    var t = document.getElementById("cc-thm"), h = "";
    h += row("compile_correct", true, "✓ proven ∀ e");
    if (fold) h += row("compileOpt_correct", true, "✓ proven ∀ e");
    if (swap) h += row("compileSwap_correct", false, "✗ unprovable");
    if (swap) {
      h += "<div class=\"goal\">case minus\n⊢ eval env b - eval env a = eval env a - eval env b</div>";
      if (agree) h += "<span class=\"agree\">This expression happens to agree: " +
        (hasMinus(target) ? "its subtraction happens to give the same answer both ways round." :
          hasMinus(src) ? "folding already turned its subtraction into a constant, so no sub reaches the swapped compiler." :
          "it has no subtraction, and + and * commute.") +
        " The theorem still fails, because it quantifies over the ones that don't.</span>";
    }
    t.innerHTML = h;
  }
  function row(name, ok, st) {
    return "<div class=\"row\"><code>" + name + "</code><span class=\"st " + (ok ? "ok" : "no") + "\">" + st + "</span></div>";
  }
  draw();
})();
