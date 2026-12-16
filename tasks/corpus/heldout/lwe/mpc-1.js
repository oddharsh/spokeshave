
(function () {
  var root = document.getElementById("demo-mpc"); if (!root) return;
  var N = 7, honest = [], traced = -1;
  for (var i = 0; i < N; i++) honest.push(true);
  var wrap = document.getElementById("mpc-nodes");
  function draw() {
    wrap.innerHTML = "";
    for (var i = 0; i < N; i++) {
      var n = document.createElement("div");
      n.className = "node" + (honest[i] ? "" : " bad") + (traced === i ? " traced" : "");
      n.dataset.i = i;
      n.innerHTML = '<div class="face">' + (honest[i] ? "⋔" : "☠") + '</div><div class="lab">node ' + (i + 1) + '</div>';
      wrap.appendChild(n);
    }
    verdict();
  }
  function verdict() {
    var h = honest.filter(Boolean).length, t = N - h;
    var bgw = h >= 5; // > 2/3 of 7
    var spdz = h >= 1;
    set("v-bgw", bgw, h + " honest, " + t + " traitor" + (t === 1 ? "" : "s"));
    set("v-spdz", spdz, h >= 1 ? "≥1 honest holds" : "0 honest");
    // tracing needs ≥1 traitor; gate the button so it doesn't look like a no-op on an all-honest grid.
    document.getElementById("mpc-trace").disabled = t < 1;
  }
  function set(id, ok, why) {
    var el = document.getElementById(id);
    el.className = "v " + (ok ? "ok" : "no");
    el.textContent = (ok ? "secure ✓" : "BROKEN ✗") + ": " + why;
  }
  wrap.addEventListener("click", function (e) {
    var n = e.target.closest(".node"); if (!n) return;
    var i = +n.dataset.i; honest[i] = !honest[i]; traced = -1; draw();
    document.getElementById("mpc-trace-out").innerHTML = "Each share is watermarked. When a key leaks, the watermark says <b>who</b> leaked it: that's traitor tracing. Make a node a traitor, then hit trace.";
  });
  document.getElementById("mpc-reset").addEventListener("click", function () {
    for (var i = 0; i < N; i++) honest[i] = true; traced = -1; draw();
  });
  document.getElementById("mpc-trace").addEventListener("click", function () {
    var traitors = []; for (var i = 0; i < N; i++) if (!honest[i]) traitors.push(i);
    var out = document.getElementById("mpc-trace-out");
    if (!traitors.length) { traced = -1; draw(); out.innerHTML = "Nothing to trace: every node is honest ⋔."; return; }
    var leaker = traitors[Math.floor((Date.now() / 137) % traitors.length)];
    traced = leaker; draw();
    out.innerHTML = "🔍 a leaked share carried watermark <span class=\"mono\">#" + (leaker + 1) + "a9f3</span> → <b>traced to node " + (leaker + 1) + "</b> (the traitor is now identifiable).";
  });
  draw();
})();
