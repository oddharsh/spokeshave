
// ── Demo 1: homomorphic addition (toy LWE) ─────────────────────────────────
(function () {
  var root = document.getElementById("demo-add"); if (!root) return;
  var BIG = 1000;
  var a = 5, b = 8, ea = 0, eb = 0;
  var $ = function (id) { return document.getElementById(id); };
  // Grouped by hand: the first Intl call in a renderer process loads ICU data,
  // about 10 ms of the first page of a visit (gotcha 92). Integers only.
  function commas(n) { return String(n).replace(/\B(?=(\d{3})+$)/g, ","); }
  function noise() { return Math.floor(Math.random() * 41); } // 0..40, well under BIG/2
  function roll() { ea = noise(); eb = noise(); render(); }
  function render() {
    var ca = a * BIG + ea, cb = b * BIG + eb, cs = ca + cb;
    var dec = Math.round(cs / BIG), tot = ea + eb;
    $("add-a").textContent = a; $("add-b").textContent = b;
    $("ct-a").textContent = commas(ca);
    $("ct-b").textContent = commas(cb);
    $("ct-sum").textContent = commas(cs);
    $("dec-out").textContent = a + " + " + b + " = " + dec + (dec === a + b ? " ✓" : " ✗");
    $("dec-noise").textContent = "(combined noise " + tot + ", rounded away)";
  }
  root.addEventListener("click", function (e) {
    var t = e.target.closest("button"); if (!t) return;
    if (t.id === "add-reroll") { roll(); return; }
    if (t.dataset.addA) { a = Math.max(0, Math.min(20, a + (+t.dataset.addA))); ea = noise(); render(); }
    if (t.dataset.addB) { b = Math.max(0, Math.min(20, b + (+t.dataset.addB))); eb = noise(); render(); }
  });
  roll();
})();

// ── Demo 2: noise corrupts the plaintext (encode → operate → decode) ────────
(function () {
  var root = document.getElementById("demo-noise"); if (!root) return;
  var SCALE = 256, HALF = 128, FLOOR = 3;       // decode rounds wrong once noise ≥ HALF
  var m = 9, noise = FLOOR, ops = 0, boots = 0;
  var $ = function (id) { return document.getElementById(id); };
  function render() {
    var ct = m * SCALE + noise, rec = Math.round(ct / SCALE), ok = rec === m;
    $("dc-m").textContent = m;
    $("dc-ct").textContent = ct;
    $("dc-hi").innerHTML = m + "&times;256";
    $("dc-lo").textContent = "noise " + noise;
    $("dc-ctn").textContent = ct;
    var rc = $("dc-rec"); rc.textContent = rec; rc.style.color = ok ? "#2c7a36" : "#c43636";
    var v = $("dc-verdict");
    v.className = ok ? "ok" : "no";
    v.innerHTML = ok ? "✓ matches the secret" : "✗ CORRUPTED: decoded " + rec + ", not " + m;
    var fill = $("nz-fill");
    fill.style.width = Math.min(100, noise / SCALE * 100) + "%";
    fill.className = "nz-fill" + (!ok ? " bad" : noise >= HALF * 0.7 ? " warn" : "");
    $("nz-meta").textContent = "noise " + noise + " / " + HALF + " (corrupt point) · ops " + ops + " · bootstraps " + boots;
  }
  function op(grow) { ops++; noise = Math.round(grow(noise)); if (noise > SCALE) noise = SCALE; render(); }
  $("dc-mup").addEventListener("click", function () { m = Math.min(15, m + 1); render(); });
  $("dc-mdn").addEventListener("click", function () { m = Math.max(0, m - 1); render(); });
  $("nz-add").addEventListener("click", function () { op(function (n) { return n + 16; }); });        // add: small bump
  $("nz-mul").addEventListener("click", function () { op(function (n) { return n * 3; }); });          // multiply: blows up faster
  $("nz-boot").addEventListener("click", function () { boots++; noise = FLOOR; render(); });           // bootstrap: refresh noise
  $("nz-reset").addEventListener("click", function () { m = 9; noise = FLOOR; ops = 0; boots = 0; render(); });
  render();
})();
