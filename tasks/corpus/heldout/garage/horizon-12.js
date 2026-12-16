
(function () {
  // single-axis-scroll: read the computed overflow-y of a hidden box styled
  // `overflow: auto clip`. Engines with single-axis scroll containers keep
  // `clip`; the legacy rule turns it into `hidden`. Runs only on click.
  var go = document.getElementById("ia-sa-go");
  var out = document.getElementById("ia-sa-out");
  var probe = document.getElementById("ia-sa-probe");
  if (!go || !out || !probe) return;
  go.addEventListener("click", function () {
    try {
      var cs = getComputedStyle(probe);
      var x = cs.overflowX, y = cs.overflowY;
      var verdict;
      if (y === "clip") verdict = "clip stays clip: this browser builds a single-axis scroll container.";
      else if (y === "hidden") verdict = "clip became hidden: the legacy rule, so the box scrolls in both axes.";
      else verdict = "an unexpected value, so this check can't say.";
      out.textContent = "overflow-x: " + x + ", overflow-y: " + y + ". " + verdict;
    } catch (e) {
      out.textContent = "getComputedStyle threw: " + (e && e.message ? e.message : e);
    }
  });
})();
// Batch B demos (Interop 2027: selectors, color, container queries, shadow DOM,
// foldables, forms). One IIFE; every handler touches only its own card, every
// feature call sits in a try/catch, and nothing hits the network or prompts.
(function () {
  var $ = function (id) { return document.getElementById(id); };
  var on = function (id, fn) { var b = $(id); if (b) b.addEventListener("click", fn); };

  // missing + powerless components: read what this browser computed for the
  // two live color-mix() swatches, next to the spec's answer.
  on("ib-cn-go", function () {
    var out = $("ib-cn-out");
    if (!out) return;
    try {
      var a = getComputedStyle($("ib-cn-a")).backgroundColor;
      var b = getComputedStyle($("ib-cn-b")).backgroundColor;
      out.textContent = "row 1, yours: " + a + "\nrow 1, spec:  oklch(0.6 0.16 145)\n" +
        "row 2, yours: " + b + "\nrow 2, spec:  oklch(0.7 0.16 30)";
    } catch (e) { out.textContent = "Couldn't read the computed values: " + e.message; }
  });

  // CSSPseudoElement: a click on the modal reports event.pseudoTarget, then closes it.
  var dlg = $("ib-pe-dlg");
  var peOut = $("ib-pe-out");
  on("ib-pe-go", function () {
    try { dlg.showModal(); } catch (e) { if (peOut) peOut.textContent = "showModal() failed: " + e.message; }
  });
  if (dlg && peOut) {
    dlg.addEventListener("click", function (e) {
      var p = e.pseudoTarget;
      var kind = p === undefined ? "undefined (this browser has no pseudoTarget)" :
        p === null ? "null (the click landed on the dialog box itself)" : String(p.type);
      peOut.textContent = "event.target:       <" + String(e.target.tagName).toLowerCase() + ">\nevent.pseudoTarget: " + kind;
      try { dlg.close(); } catch (err) { /* already closed */ }
    });
  }

  // scroll snap events: listen on the card's own rail.
  var rail = $("ib-se-rail");
  var seOut = $("ib-se-out");
  if (rail && seOut) {
    var label = function (t) { return t && t.textContent ? "\"" + t.textContent.trim() + "\"" : String(t); };
    rail.addEventListener("scrollsnapchanging", function (e) {
      try { seOut.textContent = "scrollsnapchanging: heading for " + label(e.snapTargetInline); } catch (err) { /* no SnapEvent fields */ }
    });
    rail.addEventListener("scrollsnapchange", function (e) {
      try { seOut.textContent = "scrollsnapchange: settled on " + label(e.snapTargetInline); } catch (err) { /* no SnapEvent fields */ }
    });
  }

  // var() in a size container query. Inserted by script because Lightning CSS
  // 1.33 rejects var() in a container condition, and the page's inline <style>
  // blocks all pass through it at build time. Scoped to this card's classes.
  on("ib-cq-go", function () {
    var btn = $("ib-cq-go");
    if ($("ib-cq-rule")) return;
    try {
      var s = document.createElement("style");
      s.id = "ib-cq-rule";
      s.textContent = "@container (width >= var(--ib-cq-min)) {" +
        " .ib-cq-box { background: var(--go); color: var(--grey-88); border-color: var(--go); }" +
        " .ib-cq-box .ib-yes { display: inline; } .ib-cq-box .ib-no { display: none; } }";
      ($("cq-var") || document.body).appendChild(s);
      var no = document.querySelector("#ib-cq-box .ib-no");
      if (no) no.textContent = "Rule inserted; the query doesn't match in this browser.";
      if (btn) { btn.disabled = true; btn.textContent = "Rule inserted"; }
    } catch (e) { if (btn) btn.textContent = "Insert failed: " + e.message; }
  });

  // Viewport Segments: list the rectangles. One segment on an ordinary screen.
  on("ib-vs-go", function () {
    var out = $("ib-vs-out");
    if (!out) return;
    try {
      var vp = window.viewport;
      if (!vp || !("segments" in vp)) { out.textContent = "No window.viewport.segments in this browser."; return; }
      var segs = vp.segments;
      if (!segs) { out.textContent = "window.viewport.segments is " + String(segs) + "."; return; }
      var lines = Array.prototype.map.call(segs, function (r, i) {
        return "  " + i + ": " + Math.round(r.width) + " x " + Math.round(r.height) + " at (" + Math.round(r.x) + ", " + Math.round(r.y) + ")";
      });
      out.textContent = segs.length + " segment" + (segs.length === 1 ? "" : "s") + ":\n" + lines.join("\n") +
        "\n(horizontal-viewport-segments: 2) matches: " + matchMedia("(horizontal-viewport-segments: 2)").matches;
    } catch (e) { out.textContent = "Couldn't read the segments: " + e.message; }
  });

  // Device Posture: the type plus the media query, read on demand.
  on("ib-dp-go", function () {
    var out = $("ib-dp-out");
    if (!out) return;
    try {
      var dp = navigator.devicePosture;
      if (!dp) { out.textContent = "No navigator.devicePosture in this browser."; return; }
      out.textContent = "navigator.devicePosture.type: " + dp.type +
        "\n(device-posture: folded) matches: " + matchMedia("(device-posture: folded)").matches;
    } catch (e) { out.textContent = "Couldn't read the posture: " + e.message; }
  });

  // <input type="week">: show what the browser made of the type, and the value.
  var wk = $("ib-wk-in");
  var wkOut = $("ib-wk-out");
  if (wk && wkOut) {
    var show = function () { wkOut.textContent = "type=" + wk.type + (wk.value ? ", value=" + wk.value : ""); };
    wk.addEventListener("input", show);
    wk.addEventListener("change", show);
    show();
  }
})();
  // Batch C demos (Interop 2027 cards): every one runs on a click, reads or
  // builds something local, and never touches the network or a permission.
  (function () {
    function wire(id, fn) {
      var go = document.getElementById(id + "-go");
      var out = document.getElementById(id + "-out");
      if (!go || !out) return;
      go.addEventListener("click", function () {
        try { fn(out); } catch (e) { out.textContent = "Threw: " + (e && e.name ? e.name + ": " + e.message : String(e)); }
      });
    }
    function ms(t0) { return (performance.now() - t0).toFixed(1) + "ms"; }
    function num(n) { return Number(n).toLocaleString("en-US"); }
    function fixed(n) { return typeof n === "number" ? n.toFixed(1) : String(n); }

    // Brotli in CompressionStream: this page's live DOM, gzip against brotli.
    wire("ic-br", function (out) {
      if (typeof CompressionStream !== "function") { out.textContent = "No CompressionStream in this browser."; return; }
      var bytes = new TextEncoder().encode(document.documentElement.outerHTML);
      out.textContent = "Compressing " + num(bytes.length) + " bytes...";
      function run(fmt) {
        var t0 = performance.now();
        try {
          var s = new Blob([bytes]).stream().pipeThrough(new CompressionStream(fmt));
          return new Response(s).arrayBuffer().then(function (b) {
            return "  " + fmt + ": " + num(b.byteLength) + " bytes (" + (100 * b.byteLength / bytes.length).toFixed(1) + "%), " + ms(t0);
          }, function (e) { return "  " + fmt + ": failed, " + e.message; });
        } catch (e) {
          return Promise.resolve("  " + fmt + ": " + e.name + ": " + e.message);
        }
      }
      run("gzip").then(function (g) {
        return run("brotli").then(function (b) {
          out.textContent = ["This page's live DOM, serialized: " + num(bytes.length) + " bytes", g, b, "",
            "Level is the engine's choice; the API takes a format and nothing else."].join("\n");
        });
      });
    });

    // Trusted Types: which type each sink demands, read-only.
    wire("ic-tt", function (out) {
      var tt = window.trustedTypes;
      if (!tt) { out.textContent = "No trustedTypes global in this browser."; return; }
      var plain;
      try { document.createElement("div").innerHTML = "<b>plain string</b>"; plain = "accepted (this page doesn't enforce)"; }
      catch (e) { plain = "refused: " + e.name; }
      out.textContent = [
        "div.innerHTML         wants " + tt.getPropertyType("div", "innerHTML"),
        "iframe srcdoc         wants " + tt.getAttributeType("iframe", "srcdoc"),
        "script src            wants " + tt.getAttributeType("script", "src"),
        "script.textContent    wants " + tt.getPropertyType("script", "textContent"),
        "",
        "isHTML(\"<b>hi</b>\")    " + tt.isHTML("<b>hi</b>"),
        "default policy        " + (tt.defaultPolicy ? tt.defaultPolicy.name : "none"),
        "plain string to a detached div's innerHTML: " + plain
      ].join("\n");
    });

    // Self-profiling: try the constructor on a page without Document-Policy.
    wire("ic-prof", function (out) {
      if (!("Profiler" in window)) { out.textContent = "No Profiler interface in this browser."; return; }
      var p;
      try { p = new window.Profiler({ sampleInterval: 10, maxBufferSize: 100 }); }
      catch (e) {
        out.textContent = e.name + ": " + e.message + "\n\nThe document has to arrive with\n  Document-Policy: js-profiling\nand this page doesn't send it.";
        return;
      }
      var t0 = performance.now();
      var x = 0; for (var i = 0; i < 2e6; i++) x += i % 7;
      p.stop().then(function (trace) {
        out.textContent = "Constructed and stopped after " + ms(t0) + " (busy loop sum " + x + ").\n" +
          "samples " + trace.samples.length + ", frames " + trace.frames.length + ", stacks " + trace.stacks.length;
      }, function (e) { out.textContent = "stop() rejected: " + e.message; });
    });

    // requestIdleCallback: queue one and read its deadline.
    wire("ic-ric", function (out) {
      if (!("requestIdleCallback" in window)) {
        out.textContent = "No requestIdleCallback here.\nnav.js falls back to setTimeout(run, 1500) in this browser.";
        return;
      }
      var t0 = performance.now();
      out.textContent = "Queued...";
      window.requestIdleCallback(function (d) {
        out.textContent = "Ran " + ms(t0) + " after the click.\n" +
          "timeRemaining()  " + d.timeRemaining().toFixed(1) + "ms\n" +
          "didTimeout       " + d.didTimeout;
      }, { timeout: 2000 });
    });

    // NotRestoredReasons: the navigation entry for how this page was reached.
    wire("ic-nrr", function (out) {
      var e = performance.getEntriesByType("navigation")[0];
      if (!e) { out.textContent = "No navigation timing entry."; return; }
      var lines = ["navigation type     " + e.type];
      if (!("notRestoredReasons" in e)) lines.push("notRestoredReasons  (not exposed in this browser)");
      else if (e.notRestoredReasons === null) lines.push("notRestoredReasons  null", "", "Expected unless you came Back/Forward and missed bfcache.");
      else lines.push("notRestoredReasons", JSON.stringify(e.notRestoredReasons, null, 2));
      out.textContent = lines.join("\n");
    });

    // Redirect timing: this page's own entry.
    wire("ic-rt", function (out) {
      var e = performance.getEntriesByType("navigation")[0];
      if (!e) { out.textContent = "No navigation timing entry."; return; }
      out.textContent = [
        "redirectCount   " + e.redirectCount,
        "redirectStart   " + fixed(e.redirectStart),
        "redirectEnd     " + fixed(e.redirectEnd),
        "fetchStart      " + fixed(e.fetchStart),
        "",
        e.redirectCount ? "A same-origin redirect, so every engine shows it." :
          "No redirect recorded. Load /garage/horizon/ with the slash to see one."
      ].join("\n");
    });

    // LayoutShift: sum the buffered entries for this page so far.
    wire("ic-ls", function (out) {
      if (!("LayoutShift" in window) || typeof PerformanceObserver !== "function") {
        out.textContent = "No LayoutShift entries in this browser."; return;
      }
      var list = [];
      var po = new PerformanceObserver(function (l) { list = list.concat(l.getEntries()); });
      po.observe({ type: "layout-shift", buffered: true });
      setTimeout(function () {
        list = list.concat(po.takeRecords());
        po.disconnect();
        var free = 0, input = 0, worst = null;
        list.forEach(function (s) {
          if (s.hadRecentInput) input += s.value; else free += s.value;
          if (!s.hadRecentInput && (!worst || s.value > worst.value)) worst = s;
        });
        var who = "";
        if (worst && worst.sources && worst.sources[0] && worst.sources[0].node) {
          var n = worst.sources[0].node;
          who = n.nodeName.toLowerCase() + (n.id ? "#" + n.id : "") + (typeof n.className === "string" && n.className ? "." + n.className.split(" ")[0] : "");
        }
        out.textContent = [
          "entries                 " + list.length,
          "score without input     " + free.toFixed(4),
          "score after input       " + input.toFixed(4) + " (excluded from CLS)",
          "largest unprompted      " + (worst ? worst.value.toFixed(4) + (who ? " (" + who + ")" : "") : "none"),
          "",
          "CLS takes the worst session window (5s at most), so it can't exceed the unprompted score."
        ].join("\n");
      }, 300);
    });

    // OpaqueRange: underline typos inside a real textarea.
    wire("ic-or", function (out) {
      var ta = document.getElementById("ic-or-ta");
      if (!ta || typeof ta.createValueRange !== "function") {
        out.textContent = "No createValueRange() on <textarea> in this browser."; return;
      }
      var words = ["Teh", "jumsp", "dgo"], ranges = [], lines = [];
      var box = ta.getBoundingClientRect();
      words.forEach(function (w) {
        var i = ta.value.indexOf(w);
        if (i < 0) { lines.push(w + ": not in the text any more"); return; }
        var r = ta.createValueRange(i, i + w.length);
        ranges.push(r);
        var b = r.getBoundingClientRect();
        lines.push(w + ": offsets " + r.startOffset + "-" + r.endOffset + ", " + Math.round(b.left - box.left) + "px from the left edge, has startContainer: " + ("startContainer" in r));
      });
      if (typeof Highlight === "function" && window.CSS && CSS.highlights) {
        var h = new Highlight();
        ranges.forEach(function (r) { h.add(r); });
        CSS.highlights.set("ic-typo", h);
        lines.push("", "Highlighted with ::highlight(ic-typo). Type before a typo; the underline moves.");
      } else {
        lines.push("", "No Custom Highlight API here, so the ranges exist but can't paint.");
      }
      out.textContent = lines.join("\n");
    });
  })();
// Batch D demos (webvtt, pointer-touch, bitmap-resize, aria-notify, webcodecs).
// Everything waits for a button click, touches only its own card, and makes no
// network request: the image source is drawn locally and the codec questions
// are isConfigSupported() calls, which configure nothing.
(function () {
  "use strict";
  var D = document;
  function $(id) { return D.getElementById(id); }
  function say(el, text) { if (el) el.textContent = text; }

  // ── WebVTT: parse one cue into DOM and print what came back ──
  var vttGo = $("id-vtt-go"), vttOut = $("id-vtt-out");
  if (vttGo && vttOut) vttGo.addEventListener("click", function () {
    try {
      if (!("VTTCue" in window)) { say(vttOut, "No VTTCue constructor in this browser."); return; }
      var cue = new VTTCue(0, 4, "<v Narrator>Bevels &amp; <b>title bars</b> <c.luna>in blue</c> <00:00:02.000>later</v>");
      var holder = D.createElement("div");
      holder.appendChild(cue.getCueAsHTML());
      say(vttOut, "cue.text:\n  " + cue.text + "\n\ngetCueAsHTML() serialized:\n  " + holder.innerHTML +
        "\n\nline: " + String(cue.line) + "  position: " + String(cue.position) + "  align: " + cue.align);
    } catch (e) { say(vttOut, "Threw: " + (e && e.name) + " " + (e && e.message)); }
  });

  // ── pointer events: log one gesture per pad, compressed ──
  var ptGo = $("id-pt-go"), ptOut = $("id-pt-out"), armed = false;
  if (ptGo && ptOut) ptGo.addEventListener("click", function () {
    if (armed) return;
    armed = true;
    ptGo.setAttribute("disabled", "");
    say(ptOut, "Armed. Drag across each pad (a finger shows the difference; a mouse logs the baseline).");
    var lines = [];
    ["id-pad-auto", "id-pad-none"].forEach(function (id) {
      var pad = $(id);
      if (!pad) return;
      pad.classList.add("id-live");
      var seq = [], moves = 0;
      function flush(last) {
        if (moves) seq.push("move×" + moves);
        seq.push(last);
        lines.unshift((pad.textContent || id) + ": " + seq.join(" → "));
        if (lines.length > 6) lines.length = 6;
        say(ptOut, lines.join("\n"));
        seq = []; moves = 0;
      }
      try {
        pad.addEventListener("pointerdown", function (e) { seq = [e.pointerType + " down"]; moves = 0; });
        pad.addEventListener("gotpointercapture", function () { if (moves) { seq.push("move×" + moves); moves = 0; } seq.push("captured"); });
        pad.addEventListener("pointermove", function (e) { if (seq.length && e.buttons) moves++; });
        pad.addEventListener("pointerup", function () { if (seq.length) flush("up"); });
        pad.addEventListener("pointercancel", function () { if (seq.length) flush("CANCEL"); });
      } catch (e) { say(ptOut, "Pointer events threw: " + (e && e.name)); }
    });
  });

  // ── createImageBitmap: one zone-plate source, four resize qualities ──
  var ibGo = $("id-ib-go"), ibRow = $("id-ib-row");
  if (ibGo && ibRow) ibGo.addEventListener("click", function () {
    try {
      if (typeof createImageBitmap !== "function") { ibRow.textContent = "No createImageBitmap here."; return; }
      var cs = getComputedStyle(ibRow);
      var ink = cs.getPropertyValue("--ink").trim() || "black";
      var paper = cs.getPropertyValue("--row-alt").trim() || "white";
      // A zone plate: rings whose frequency climbs to 0.5 cycles/px at the edge, so
      // a 4x downscale must either average the outer rings to flat grey or alias them
      // into false rings. Drawn as an alpha mask, then tinted with the --ink token.
      var mask = D.createElement("canvas");
      mask.width = 256; mask.height = 256;
      var m = mask.getContext("2d"), src = D.createElement("canvas");
      src.width = 256; src.height = 256;
      var c = src.getContext("2d");
      if (!m || !c) { ibRow.textContent = "No 2D canvas here."; return; }
      var img = m.createImageData(256, 256), px = img.data;
      for (var y = 0; y < 256; y++) for (var x = 0; x < 256; x++) {
        var dx = x - 128, dy = y - 128;
        px[(y * 256 + x) * 4 + 3] = Math.round(255 * (0.5 + 0.5 * Math.cos(Math.PI * (dx * dx + dy * dy) / 256)));
      }
      m.putImageData(img, 0, 0);
      m.globalCompositeOperation = "source-in";
      m.fillStyle = ink; m.fillRect(0, 0, 256, 256);
      c.fillStyle = paper; c.fillRect(0, 0, 256, 256);
      c.drawImage(mask, 0, 0);
      ibRow.textContent = "";
      ["pixelated", "low", "medium", "high"].forEach(function (q) {
        var fig = D.createElement("figure"), cv = D.createElement("canvas"), cap = D.createElement("figcaption");
        cv.width = 64; cv.height = 64;
        cap.textContent = q;
        fig.appendChild(cv); fig.appendChild(cap); ibRow.appendChild(fig);
        var opts = /** @type {any} */ ({ resizeWidth: 64, resizeHeight: 64, resizeQuality: q });
        createImageBitmap(src, opts).then(function (bm) {
          var x2 = cv.getContext("2d");
          if (x2) { x2.imageSmoothingEnabled = false; x2.drawImage(bm, 0, 0); }
          cap.textContent = q + " · " + bm.width + "×" + bm.height;
          bm.close();
        }, function (e) { cap.textContent = q + " · rejected (" + (e && e.name) + ")"; });
      });
    } catch (e) { ibRow.textContent = "Threw: " + (e && e.name); }
  });

  // ── ariaNotify: one announcement, on request ──
  var anGo = $("id-an-go"), anOut = $("id-an-out");
  if (anGo && anOut) anGo.addEventListener("click", function () {
    try {
      var d = /** @type {any} */ (D);
      if (typeof d.ariaNotify !== "function") { say(anOut, "document.ariaNotify isn't a function here, so nothing was sent."); return; }
      d.ariaNotify("Horizon: this sentence came from ariaNotify, with no live region on the page.");
      say(anOut, "Sent at " + new Date().toLocaleTimeString() + ". A running screen reader should have spoken it; nothing else on the page changed.");
    } catch (e) { say(anOut, "Threw: " + (e && e.name) + " " + (e && e.message)); }
  });

  // ── WebCodecs: what would this engine configure? ──
  var wcGo = $("id-wc-go"), wcOut = $("id-wc-out");
  if (wcGo && wcOut) wcGo.addEventListener("click", function () {
    var W = /** @type {any} */ (window);
    var rows = [], jobs = [];
    function yn(v) { return v ? "yes" : "no"; }
    function add(label, p) {
      var row = { label: label, val: "…" };
      rows.push(row);
      jobs.push(Promise.resolve().then(function () { return p(); })
        .then(function (v) { row.val = yn(v); }, function (e) { row.val = "threw " + (e && e.name); }));
    }
    var video = [["H.264", "avc1.42001f"], ["VP8", "vp8"], ["VP9", "vp09.00.10.08"], ["AV1", "av01.0.04M.08"], ["HEVC", "hvc1.1.6.L93.B0"]];
    if (W.VideoEncoder) video.forEach(function (v) {
      add("VideoEncoder " + v[0], function () {
        return W.VideoEncoder.isConfigSupported({ codec: v[1], width: 640, height: 480 }).then(function (r) { return r.supported; });
      });
    }); else rows.push({ label: "VideoEncoder", val: "absent" });
    if (W.AudioEncoder) [["Opus", "opus"], ["AAC", "mp4a.40.2"]].forEach(function (a) {
      add("AudioEncoder " + a[0], function () {
        return W.AudioEncoder.isConfigSupported({ codec: a[1], sampleRate: 48000, numberOfChannels: 2 }).then(function (r) { return r.supported; });
      });
    }); else rows.push({ label: "AudioEncoder", val: "absent" });
    if (W.ImageDecoder) ["image/jpeg", "image/avif", "image/jxl", "image/webp"].forEach(function (t) {
      add("ImageDecoder " + t, function () { return W.ImageDecoder.isTypeSupported(t); });
    }); else rows.push({ label: "ImageDecoder", val: "absent" });
    say(wcOut, "asking…");
    Promise.all(jobs).then(function () {
      say(wcOut, rows.map(function (r) { return (r.label + "                         ").slice(0, 26) + r.val; }).join("\n"));
    });
  });
})();
    