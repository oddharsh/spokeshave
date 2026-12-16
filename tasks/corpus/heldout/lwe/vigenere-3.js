
// ── Demo C: columnar transposition (single + double) ────────────────────────
(function () {
  var V = document.getElementById("demo-colt"); if (!V) return;
  var pt = document.getElementById("ct-pt"), k1 = document.getElementById("ct-k1"),
      dbl = document.getElementById("ct-dbl"), k2 = document.getElementById("ct-k2"),
      view = document.getElementById("ct-view"), out = document.getElementById("ct-out");
  function clean(s) { s = (s || "").toUpperCase(); var o = ""; for (var i = 0; i < s.length; i++) { var c = s.charCodeAt(i); if (c >= 65 && c <= 90) o += s[i]; } return o; }
  // rank[col] = position of that column's keyword letter in alphabetical order (ties left-to-right)
  function ranks(key) {
    var idx = key.split("").map(function (ch, i) { return { ch: ch, i: i }; });
    idx.sort(function (a, b) { return a.ch < b.ch ? -1 : a.ch > b.ch ? 1 : a.i - b.i; });
    var r = new Array(key.length); idx.forEach(function (o, k) { r[o.i] = k; }); return r;
  }
  function transpose(text, key) {
    var cols = key.length, rk = ranks(key), rows = Math.ceil(text.length / cols) || 1, grid = [];
    for (var r = 0; r < rows; r++) grid.push(text.slice(r * cols, r * cols + cols).split(""));
    var order = rk.map(function (v, c) { return { v: v, c: c }; }).sort(function (a, b) { return a.v - b.v; }).map(function (o) { return o.c; });
    var ct = ""; order.forEach(function (c) { for (var r = 0; r < rows; r++) { if (grid[r][c] != null) ct += grid[r][c]; } });
    return { grid: grid, rk: rk, order: order, cols: cols, rows: rows, ct: ct, key: key };
  }
  function esc(s) { return String(s).replace(/[&<>]/g, function (c) { return c == "&" ? "&amp;" : c == "<" ? "&lt;" : "&gt;"; }); }
  function gridHtml(t, label) {
    var h = '<div class="ct-stage"><div class="ct-cap">' + label + ' &middot; key <b>' + esc(t.key) + '</b></div><table class="ct-grid"><tr class="ct-rank">';
    for (var c = 0; c < t.cols; c++) h += "<th>" + (t.rk[c] + 1) + "</th>";
    h += '</tr><tr class="ct-key">';
    for (var c2 = 0; c2 < t.cols; c2++) h += "<td>" + esc(t.key[c2]) + "</td>";
    h += "</tr>";
    for (var r = 0; r < t.rows; r++) { h += "<tr>"; for (var c3 = 0; c3 < t.cols; c3++) { var ch = t.grid[r][c3]; h += "<td>" + (ch != null ? esc(ch) : "") + "</td>"; } h += "</tr>"; }
    h += '</table><div class="ct-read">read columns: ' + t.order.map(function (c) { return esc(t.key[c]); }).join(" → ") + "</div></div>";
    return h;
  }
  function group5(s) { return s.replace(/(.{5})/g, "$1 ").trim(); }
  function run() {
    var text = clean(pt.value), key1 = clean(k1.value) || "KEY", isD = dbl.checked;
    k2.style.display = isD ? "" : "none";
    var cap = "";
    if (text.length > 60) { text = text.slice(0, 60); cap = " (first 60 letters)"; }
    if (!text) { view.innerHTML = ""; out.innerHTML = '<span class="lbl">type a message</span>'; return; }
    var t1 = transpose(text, key1), html = gridHtml(t1, "pass 1"), ct = t1.ct;
    if (isD) { var key2 = clean(k2.value) || "KEY"; var t2 = transpose(ct, key2); html += gridHtml(t2, "pass 2 (on pass-1 ciphertext)"); ct = t2.ct; }
    view.innerHTML = html;
    out.innerHTML = '<span class="lbl">ciphertext' + cap + '</span>\n<span class="ct">' + esc(group5(ct)) + "</span>";
  }
  [pt, k1, k2].forEach(function (el) { el.addEventListener("input", run); });
  dbl.addEventListener("change", run);
  [].forEach.call(V.querySelectorAll("[data-colt]"), function (b) {
    b.addEventListener("click", function () {
      var p = b.getAttribute("data-colt");
      if (p === "kry") { pt.value = "ATTACK THE BRIDGE AT NOON"; k1.value = "KRYPTOS"; dbl.checked = false; }
      else { pt.value = "WE ARE DISCOVERED FLEE AT ONCE"; k1.value = "ZEBRAS"; dbl.checked = false; }
      run();
    });
  });
  run();
})();
