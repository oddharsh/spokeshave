
(function () {
  "use strict";
  var enc = new TextEncoder();

  var SAMPLE =
    "A resto-mod keeps the soul and swaps the guts: a 1973 air-cooled body over " +
    "a modern flat-six, period dials lit by hidden LEDs. This site is the same " +
    "idea applied to a personal homepage, a 2003 Outlook-Express shell over a " +
    "2026 edge runtime. Content-addressing is the quiet engine underneath: every " +
    "photo is named by what it is, not where it lives, so the cache can trust it " +
    "forever and an edit only touches what actually changed.";

  // deterministic 256-entry gear table (xorshift32), no Math.random (stable build)
  var GEAR = (function () {
    var s = 0x1bf52 >>> 0, g = new Uint32Array(256);
    for (var i = 0; i < 256; i++) {
      s ^= s << 13; s >>>= 0; s ^= s >>> 17; s ^= s << 5; s >>>= 0;
      g[i] = s >>> 0;
    }
    return g;
  })();

  function fixedChunks(bytes, size) {
    var out = [];
    for (var i = 0; i < bytes.length; i += size) out.push({ off: i, len: Math.min(size, bytes.length - i) });
    if (!out.length) out.push({ off: 0, len: 0 });
    return out;
  }

  // FastCDC with normalized chunking (two masks around the average size)
  function fastcdc(bytes, minS, avgS, maxS) {
    var out = [], n = bytes.length, off = 0;
    var bits = Math.floor(Math.log2(avgS));
    var maskS = (Math.pow(2, bits + 2) - 1) >>> 0;  // before avg: rarer cuts
    var maskL = (Math.pow(2, bits - 2) - 1) >>> 0;  // after avg: commoner cuts
    if (!n) return [{ off: 0, len: 0 }];
    while (off < n) {
      var remaining = n - off;
      if (remaining <= minS) { out.push({ off: off, len: remaining }); break; }
      var normal = Math.min(off + avgS, n);
      var max = Math.min(off + maxS, n);
      var hash = 0, i = off + minS, found = false;
      for (; i < max; i++) {
        hash = ((hash << 1) + GEAR[bytes[i]]) >>> 0;
        var mask = i < normal ? maskS : maskL;
        if ((hash & mask) === 0) { i++; found = true; break; }
      }
      var cut = found ? i : max;
      out.push({ off: off, len: cut - off });
      off = cut;
    }
    return out;
  }

  async function hashChunks(bytes, chunks) {
    // hash all chunks concurrently so the engine can overlap the (off-thread)
    // digests, instead of one serial round-trip to the crypto thread per chunk.
    // Matters on the dropped-big-file path (hundreds of chunks).
    var bufs = await Promise.all(chunks.map(function (c) {
      return crypto.subtle.digest("SHA-256", bytes.subarray(c.off, c.off + c.len));
    }));
    chunks.forEach(function (c, i) {
      var u = new Uint8Array(bufs[i]), hex = "";
      for (var b = 0; b < 6; b++) hex += u[b].toString(16).padStart(2, "0");
      c.hash = hex;
    });
    return chunks;
  }

  function pxWidth(len) { return Math.max(12, Math.min(160, Math.round(len * 1.4))); }

  function render(container, chunks, v1set) {
    container.textContent = "";
    var frag = document.createDocumentFragment();
    chunks.forEach(function (c) {
      var el = document.createElement("span");
      var cls = "chunk ";
      if (!v1set) cls += "neutral";
      else if (v1set.has(c.hash)) cls += "shared";
      else cls += "changed";
      el.className = cls;
      el.style.width = pxWidth(c.len) + "px";
      el.textContent = (c.hash || "").slice(0, 4);
      el.title = c.len + " bytes · sha256:" + (c.hash || "?") + "…";
      frag.appendChild(el);
    });
    container.appendChild(frag);
  }

  function deltaStats(chunks, v1set, totalBytes) {
    if (!v1set) return chunks.length + " chunks · " + totalBytes + " B · snapshot to compare";
    var changed = 0, dbytes = 0;
    chunks.forEach(function (c) { if (!v1set.has(c.hash)) { changed++; dbytes += c.len; } });
    var pct = totalBytes ? Math.round((dbytes / totalBytes) * 100) : 0;
    var cls = pct > 50 ? "delta-bad" : "delta-good";
    return chunks.length + " chunks · " + (chunks.length - changed) + " shared · " +
      "<span class='" + cls + "'>re-send " + dbytes + " B (" + pct + "%)</span>";
  }

  var ta = document.getElementById("ta");
  var fixedC = document.getElementById("fixed-chunks"), cdcC = document.getElementById("cdc-chunks");
  var fixedS = document.getElementById("fixed-stats"), cdcS = document.getElementById("cdc-stats");
  var v1 = null; // { fixed:Set, cdc:Set }
  var token = 0;

  async function refresh() {
    var my = ++token;
    var bytes = enc.encode(ta.value);
    var fx = fixedChunks(bytes, 40);
    var cd = fastcdc(bytes, 16, 40, 120);
    await hashChunks(bytes, fx);
    if (my !== token) return;
    await hashChunks(bytes, cd);
    if (my !== token) return;
    render(fixedC, fx, v1 && v1.fixed);
    render(cdcC, cd, v1 && v1.cdc);
    fixedS.innerHTML = deltaStats(fx, v1 && v1.fixed, bytes.length);
    cdcS.innerHTML = deltaStats(cd, v1 && v1.cdc, bytes.length);
  }

  document.getElementById("snap").addEventListener("click", async function () {
    var bytes = enc.encode(ta.value);
    var fx = fixedChunks(bytes, 40), cd = fastcdc(bytes, 16, 40, 120);
    await hashChunks(bytes, fx); await hashChunks(bytes, cd);
    v1 = { fixed: new Set(fx.map(function (c) { return c.hash; })), cdc: new Set(cd.map(function (c) { return c.hash; })) };
    refresh();
  });
  document.getElementById("insert").addEventListener("click", function () {
    ta.value = "// edit " + Date.now().toString(36) + ": one new line up top.\n" + ta.value;
    refresh();
  });
  document.getElementById("reset").addEventListener("click", function () {
    ta.value = SAMPLE; v1 = null; refresh();
  });

  var t;
  ta.addEventListener("input", function () { clearTimeout(t); t = setTimeout(refresh, 160); });

  ta.value = SAMPLE;
  refresh();

  // ── big-file demo ──
  var drop = document.getElementById("drop"), fileInput = document.getElementById("file");
  var fileC = document.getElementById("file-chunks"), fileS = document.getElementById("file-stats");

  // a dropped file's name is the one string on this page that comes from outside
  // it, and the stats line below is built with innerHTML for the <b> and the
  // dedup badge. Escape the name rather than drop the markup.
  function esc(s) { return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;"); }

  async function handleFile(file) {
    if (!file) return;
    fileS.textContent = "chunking " + file.name + " …";
    var buf = new Uint8Array(await file.arrayBuffer());
    var cd = fastcdc(buf, 2048, 8192, 32768);
    await hashChunks(buf, cd);
    var seen = new Set(), unique = 0, dupBytes = 0;
    cd.forEach(function (c) { if (seen.has(c.hash)) dupBytes += c.len; else { seen.add(c.hash); unique++; } });
    fileC.style.display = "flex";
    fileC.textContent = "";
    var frag = document.createDocumentFragment();
    var shown = cd.slice(0, 80);
    shown.forEach(function (c) {
      var el = document.createElement("span");
      el.className = "chunk neutral";
      el.style.width = Math.max(4, Math.min(90, Math.round(c.len / 360))) + "px";
      el.title = c.len + " bytes · sha256:" + c.hash + "…";
      frag.appendChild(el);
    });
    fileC.appendChild(frag);
    var avg = Math.round(buf.length / cd.length);
    fileS.innerHTML = "<b>" + esc(file.name) + "</b> · " + (buf.length / 1024).toFixed(1) + " KB · " +
      cd.length + " chunks (avg " + avg + " B) · " + unique + " unique" +
      (dupBytes ? " · <span class='delta-good'>dedup saves " + (dupBytes / 1024).toFixed(1) + " KB</span>" : "") +
      (cd.length > 80 ? " · showing first 80" : "");
  }

  fileInput.addEventListener("change", function () { handleFile(fileInput.files[0]); });
  drop.addEventListener("keydown", function (e) { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); fileInput.click(); } });
  ["dragenter", "dragover"].forEach(function (ev) { drop.addEventListener(ev, function (e) { e.preventDefault(); drop.classList.add("over"); }); });
  ["dragleave", "drop"].forEach(function (ev) { drop.addEventListener(ev, function (e) { e.preventDefault(); drop.classList.remove("over"); }); });
  drop.addEventListener("drop", function (e) { if (e.dataTransfer.files[0]) handleFile(e.dataTransfer.files[0]); });
})();
