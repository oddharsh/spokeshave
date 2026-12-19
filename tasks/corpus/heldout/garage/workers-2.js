
(function(){
  "use strict";
  var PROBE_AVIF = "/i/XT507333.1a02d9e9.avif";
  var btn = document.getElementById("probe-btn");
  var out = document.getElementById("probe-out");
  function esc(s){ return String(s == null ? "" : s).replace(/[&<>]/g, function(c){ return c === "&" ? "&amp;" : c === "<" ? "&lt;" : "&gt;"; }); }
  function row(label, path, cc, cf){
    return "<tr><td>" + esc(label) + "</td><td class=\"m\">" + esc(path) +
      "</td><td class=\"m\">" + esc(cc || "(none)") + "</td><td class=\"m\">" + esc(cf || "(none)") + "</td></tr>";
  }
  if (btn) btn.addEventListener("click", async function(){
    btn.disabled = true;
    out.innerHTML = "<p class=\"note\" style=\"margin:6px 0\">probing 3 live paths&hellip;</p>";
    var targets = [
      { label: "avif thumb (static)",       path: PROBE_AVIF, method: "GET" },
      { label: "nav.js (static)",           path: "/nav.js",  method: "GET" },
      { label: "homepage (worker, cached)", path: "/",        method: "HEAD" }
    ];
    var rows = "";
    for (var i = 0; i < targets.length; i++){
      var t = targets[i];
      try {
        var r = await fetch(t.path, { method: t.method, cache: "no-store" });
        rows += row(t.label, t.path, r.headers.get("cache-control"), r.headers.get("cf-cache-status"));
      } catch(e){
        rows += row(t.label, t.path, "error", String(e));
      }
    }
    out.innerHTML =
      "<table class=\"cmp\"><thead><tr><th>path</th><th>url</th><th>cache-control</th><th>cf-cache-status</th></tr></thead><tbody>" +
      rows + "</tbody></table>" +
      "<p class=\"note\" style=\"margin:6px 0 0\">The 2 static rows stay off <code>run_worker_first</code>, so they skip the Worker even on a cache MISS (a <code>cf-cache-status</code> of HIT means Cloudflare's edge cache answered directly). Since 2026-07-31, <code>/</code> is a cached deterministic document served through <code>CachedPages</code> rather than <code>no-cache</code>.</p>";
    btn.disabled = false;
  });
})();
