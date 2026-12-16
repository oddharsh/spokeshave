
(function () {
  var U8 = new TextEncoder();
  var hex = function (n) { return n.toString(16).toUpperCase().padStart(2, "0"); };
  var cps = function (s) { return Array.from(s); };

  // ── Demo 1: same text, different bytes ──────────────────────────────────────
  var encIn = document.getElementById("enc-input"), rows = document.getElementById("enc-rows"), totals = document.getElementById("enc-totals");
  function renderEnc() {
    var s = encIn.value, chars = cps(s).filter(function (c) { return c !== " " || true; });
    rows.innerHTML = "";
    var t8 = 0, t32 = 0, asciiOk = true, tA = 0, count = 0;
    cps(s).forEach(function (c) {
      if (c === " ") { /* still count spaces */ }
      var cp = c.codePointAt(0);
      var u8 = U8.encode(c), u8hex = Array.from(u8).map(hex).join(" ");
      var ascii = cp < 128 ? String(cp) : null;
      if (ascii === null) asciiOk = false; else tA += 1;
      t8 += u8.length; t32 += 4; count++;
      var tr = document.createElement("tr");
      tr.innerHTML = '<td class="ch">' + (c === " " ? "␠" : escapeHtml(c)) + '</td>' +
        '<td class="cp">U+' + cp.toString(16).toUpperCase().padStart(4, "0") + '</td>' +
        '<td>' + (ascii !== null ? '<span class="by">' + ascii + '</span>' : '<span class="na">—</span>') + '</td>' +
        '<td class="by">' + u8hex + ' <span style="color:#66707d">(' + u8.length + ')</span></td>' +
        '<td class="by">00 ' + hex((cp >> 16) & 255) + " " + hex((cp >> 8) & 255) + " " + hex(cp & 255) + ' <span style="color:#66707d">(4)</span></td>';
      rows.appendChild(tr);
    });
    var tiles = [
      { b: "ASCII", n: asciiOk ? tA : "✗", u: asciiOk ? "bytes" : "can't encode", cls: asciiOk ? "" : "na" },
      { b: "UTF-8", n: t8, u: "bytes", cls: "" },
      { b: "UTF-16", n: cps(s).reduce(function (a, c) { return a + (c.codePointAt(0) > 0xFFFF ? 4 : 2); }, 0), u: "bytes", cls: "" },
      { b: "UTF-32", n: t32, u: "bytes", cls: "" },
    ];
    // the smallest encoding that can hold the text wins; ties share the tile
    var best = Math.min.apply(null, tiles.filter(function (x) { return x.cls !== "na"; }).map(function (x) { return x.n; }));
    tiles.forEach(function (x) { if (x.n === best) x.cls = "win"; });
    totals.innerHTML = tiles.map(function (x) {
      return '<div class="tcard ' + x.cls + '"><b>' + x.b + '</b><span class="n">' + x.n + '</span><span class="u">' + x.u + '</span></div>';
    }).join("");
  }
  function escapeHtml(s){return s.replace(/[&<>]/g,function(c){return{"&":"&amp;","<":"&lt;",">":"&gt;"}[c];});}
  encIn.addEventListener("input", renderEnc);
  document.querySelectorAll("#demo-enc .preset").forEach(function (b) { b.addEventListener("click", function () { encIn.value = b.dataset.set; renderEnc(); }); });
  renderEnc();

  // ── Demo 2: how the bits pack ───────────────────────────────────────────────
  var anatIn = document.getElementById("anat-input"), anatBytes = document.getElementById("anat-bytes"), anatRe = document.getElementById("anat-reassemble");
  // marker-bit count per leading byte by total length
  var LEAD = { 1: 1, 2: 3, 3: 4, 4: 5 }; // bits of prefix on the lead byte (0…, 110…, 1110…, 11110…)
  function renderAnat() {
    var c = cps(anatIn.value)[0]; if (!c) { anatBytes.innerHTML = ""; anatRe.innerHTML = ""; return; }
    var cp = c.codePointAt(0), u8 = U8.encode(c), n = u8.length;
    anatBytes.innerHTML = "";
    var payloadBits = "";
    Array.from(u8).forEach(function (byte, i) {
      var bin = byte.toString(2).padStart(8, "0");
      var markLen = (i === 0) ? LEAD[n] : 2; // continuation bytes start "10"
      var mark = bin.slice(0, markLen), pay = bin.slice(markLen);
      payloadBits += pay;
      var lab = i === 0 ? (n === 1 ? "ASCII (0…)" : n + "-byte start (" + mark + ")") : "continuation (10…)";
      var el = document.createElement("div"); el.className = "byte";
      el.innerHTML = '<span class="mark">' + mark + '</span><span class="pay">' + pay + '</span>' +
        '<span class="lab">byte ' + (i + 1) + ' &middot; ' + lab + '</span>';
      anatBytes.appendChild(el);
    });
    var reassembled = parseInt(payloadBits, 2);
    anatRe.innerHTML = 'payload bits → <span class="pay">' + payloadBits + '</span><br>' +
      '= <b>U+' + reassembled.toString(16).toUpperCase().padStart(4, "0") + '</b> = <b>' + escapeHtml(c) + '</b> ' +
      (reassembled === cp ? "✓ recovered" : "");
  }
  anatIn.addEventListener("input", renderAnat);
  document.querySelectorAll("#demo-anat .preset").forEach(function (b) { b.addEventListener("click", function () { anatIn.value = b.dataset.anat; renderAnat(); }); });
  renderAnat();
})();
