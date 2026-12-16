
// The 8 CSS capability chips above evaluate through @supports directly. Only
// the 3 JS/DOM interface probes run here.
(function () {
  var sup = function (fn) { try { return !!fn(); } catch (e) { return null; } };
  var FEATS = [
    ["jspi", function () { return typeof WebAssembly !== "undefined" && typeof WebAssembly.Suspending === "function"; }],
    ["stream-from", function () { return typeof ReadableStream !== "undefined" && typeof ReadableStream.from === "function"; }],
    ["model", function () { return "HTMLModelElement" in window; }]
  ];
  FEATS.forEach(function (f) {
    var ok = sup(f[1]);
    var c = document.querySelector('#caps [data-f="' + f[0] + '"]');
    if (ok !== null) c.classList.add(ok ? "yes" : "no");
  });
})();
