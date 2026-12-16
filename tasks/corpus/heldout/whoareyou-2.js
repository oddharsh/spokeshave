
(function () {
  // The referrer row. The values request's own Referer is this page, so the
  // Worker cannot report what the page request carried; document.referrer is
  // exactly that, read where it lives.
  function ref() {
    var els = document.querySelectorAll("[data-referrer]");
    for (var i = 0; i < els.length; i++) els[i].textContent = document.referrer || "(none)";
  }
  ref();
  document.addEventListener("island", ref);
  var grid = document.getElementById("trace-grid");
  var note = document.getElementById("trace-note");
  if (!grid || !note || !window.fetch) return;
  var PRETTY = { plaintext: "no, sent in the clear", encrypted: "yes (ECH)", off: "no", on: "yes", none: "none" };
  fetch("/cdn-cgi/trace", { cache: "no-store" })
    .then(function (r) { if (!r.ok) throw new Error("HTTP " + r.status); return r.text(); })
    .then(function (text) {
      var kv = {};
      text.trim().split("\n").forEach(function (line) {
        var i = line.indexOf("=");
        if (i > 0) kv[line.slice(0, i)] = line.slice(i + 1);
      });
      var missing = 0;
      grid.querySelectorAll("[data-trace]").forEach(function (cell) {
        var raw = kv[cell.getAttribute("data-trace")];
        if (raw === undefined) { cell.textContent = "not reported"; cell.className = "dim"; missing++; return; }
        cell.textContent = PRETTY[raw] || raw;
      });
      note.textContent = "Read from /cdn-cgi/trace by your browser at " + new Date().toISOString() +
        (missing ? " (" + missing + " field(s) absent from the response)" : "") + ".";
    })
    .catch(function (e) {
      grid.querySelectorAll("[data-trace]").forEach(function (cell) { cell.textContent = "unavailable"; cell.className = "dim"; });
      note.textContent = "Could not reach /cdn-cgi/trace (" + e.message + ").";
    });
})();
