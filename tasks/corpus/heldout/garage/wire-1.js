
(function(){
  "use strict";
  var btn = document.getElementById("probe-btn");
  var out = document.getElementById("probe-out");
  function esc(s){ return String(s == null ? "" : s).replace(/[&<>]/g, function(c){ return c === "&" ? "&amp;" : c === "<" ? "&lt;" : "&gt;"; }); }
  if (btn) btn.addEventListener("click", async function(){
    btn.disabled = true;
    out.innerHTML = "<p class=\"note\" style=\"margin:6px 0\">two GETs each against /reading and /ledger/lines.html&hellip;</p>";
    var rows = "";
    for (var path of ["/reading", "/ledger/lines.html"]) {
      var vals = [];
      for (var i = 0; i < 2; i++) {
        try {
          var r = await fetch(path, { cache: "no-store" });
          vals.push(r.headers.get("x-edge-cache") || "(none)");
        } catch (e) { vals.push("error"); }
        if (i === 0) await new Promise(function(res){ setTimeout(res, 800); });
      }
      rows += "<tr><td class=\"m\">" + esc(path) + "</td><td class=\"m\">" + esc(vals[0]) + "</td><td class=\"m\">" + esc(vals[1]) + "</td></tr>";
    }
    out.innerHTML = "<table class=\"cmp\"><thead><tr><th>path</th><th>1st GET</th><th>2nd GET</th></tr></thead><tbody>" + rows + "</tbody></table>" +
      "<p class=\"note\" style=\"margin:6px 0 0\">On a hit the worker never re-rendered the page; the colo answered. The header is set by the site's <code>cachedRender</code> wrapper, so <code>(none)</code> means a route outside the cache layer.</p>";
    btn.disabled = false;
  });
})();
