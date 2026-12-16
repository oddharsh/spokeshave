
      /* Demos for the 2026-07-30 sweep batch. Every one degrades to a message
         rather than throwing, so a browser missing the feature reads WHY. */
      (function () {
        // ── Sanitizer API ──
        var sanGo = document.getElementById("san-go");
        if (sanGo) {
          var esc = function (s) { return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;"); };
          // Parse into an INERT document, which has no browsing context: images
          // never fetch and event-handler attributes never fire. Both panes report
          // the markup that survived, as text. A live detached node used to take
          // the default payload, so `src=x` 404'd and onerror ran alert(1).
          //
          // The parse waits for the click. Chrome 157 reports a script-src-attr
          // violation the moment a parser sets an inline handler, wherever the
          // parse happens: this inert document, a <template>, setHTML() and
          // Document.parseHTML() each reported one, and the same markup without
          // onerror reported none (measured 2026-11-13). Parsing on load logged 2
          // CSP errors on every visit; a click logs them because the reader asked.
          // browser:check's csp reading fails if a load parses one again.
          var inert = document.implementation.createHTMLDocument("");
          var run = function () {
            var src = document.getElementById("san-in").value;
            var a = inert.createElement("div");
            var b = inert.createElement("div");
            try { a.setHTMLUnsafe(src); } catch (e) { a.innerHTML = src; }
            if (typeof b.setHTML === "function") {
              b.setHTML(src);
            } else {
              b.textContent = src;  // honest fallback: escaped, not sanitized
            }
            document.getElementById("san-unsafe").textContent = a.innerHTML || "(empty)";
            document.getElementById("san-safe").textContent =
              (typeof b.setHTML === "function")
                ? (b.innerHTML || "(everything was stripped)")
                : "no setHTML() here, so this pane just escaped the input:\n" + esc(src);
          };
          sanGo.addEventListener("click", run);
        }

        // ── the TC39 trio ──
        var tcGo = document.getElementById("tc39-go");
        if (tcGo) {
          tcGo.addEventListener("click", function () {
            var lines = [];
            var naive = [1e20, 0.1, -1e20].reduce(function (a, b) { return a + b; }, 0);
            if (typeof Math.sumPrecise === "function") {
              lines.push("Math.sumPrecise([1e20, 0.1, -1e20]) -> " + Math.sumPrecise([1e20, 0.1, -1e20]));
              lines.push("  naive + reduce gives      -> " + naive + "   (the 0.1 fell off the end)");
            } else { lines.push("Math.sumPrecise: not in this browser (naive sum gives " + naive + ")"); }

            if (typeof Map.prototype.getOrInsert === "function") {
              var m = new Map([["photos", 158]]);
              lines.push("");
              lines.push("getOrInsert('photos', 0)  -> " + m.getOrInsert("photos", 0) + "   (kept the existing value)");
              lines.push("getOrInsert('tracks', 0)  -> " + m.getOrInsert("tracks", 0) + "     (inserted the default)");
            } else { lines.push(""); lines.push("Map.prototype.getOrInsert: not in this browser"); }

            if (typeof Iterator !== "undefined" && typeof Iterator.concat === "function") {
              lines.push("");
              lines.push("[...Iterator.concat([1,2], [3,4])] -> [" + Array.from(Iterator.concat([1, 2], [3, 4])).join(", ") + "]");
            } else { lines.push(""); lines.push("Iterator.concat: not in this browser"); }
            document.getElementById("tc39-out").textContent = lines.join("\n");
          });
        }

        // ── @supports at-rule() ──
        var sarOut = document.getElementById("sar-out");
        if (sarOut) {
          var probes = [
            ["at-rule(@container)", function () { return CSS.supports("at-rule(@container)"); }],
            ["at-rule(@scope)", function () { return CSS.supports("at-rule(@scope)"); }],
            ["at-rule(@function)", function () { return CSS.supports("at-rule(@function)"); }],
            ["selector(:has(a))  [old style]", function () { return CSS.supports("selector(:has(a))"); }],
            ["(display: grid)    [old style]", function () { return CSS.supports("display", "grid"); }]
          ];
          sarOut.textContent = probes.map(function (p) {
            var v;
            try { v = p[1]() ? "yes" : "no"; } catch (e) { v = "threw"; }
            return p[0] + "  ->  " + v;
          }).join("\n") + "\n\nThe last two work everywhere; the at-rule() ones\nreturn no in engines that can't parse the function.";
        }

        // ── focusVisible ──
        var fvOn = document.getElementById("fv-on");
        if (fvOn) {
          var tgt = document.getElementById("fv-target");
          fvOn.addEventListener("click", function () { tgt.focus({ focusVisible: true }); });
          document.getElementById("fv-off").addEventListener("click", function () { tgt.focus({ focusVisible: false }); });
        }

        // ── paintTime / presentationTime ──
        var ptGo = document.getElementById("pt-go");
        if (ptGo) {
          ptGo.addEventListener("click", function () {
            var out = [];
            var paints = performance.getEntriesByType("paint");
            if (!paints.length) {
              // An empty list has two very different causes, and guessing the
              // wrong one sends you debugging the engine instead of the tab: a
              // document that is not visible defers paint entirely, so an
              // automated or backgrounded browser reports zero entries no
              // matter how well it implements paint timing. Check visibility
              // before blaming support.
              out.push(document.visibilityState !== "visible"
                ? "No paint entries yet, because this document isn't visible\n" +
                  "(visibilityState: " + document.visibilityState + "). Browsers defer paint until it is,\n" +
                  "so this is the tab, not the feature. Foreground it and press again."
                : "No paint entries, and this document IS visible, so this browser\n" +
                  "likely doesn't implement paint timing at all.");
            }
            paints.forEach(function (e) {
              var row = e.name + ": startTime=" + e.startTime.toFixed(1) + "ms";
              if ("paintTime" in e) row += "  paintTime=" + Number(e.paintTime).toFixed(1) + "ms";
              if ("presentationTime" in e && e.presentationTime != null) row += "  presentationTime=" + Number(e.presentationTime).toFixed(1) + "ms";
              if (!("paintTime" in e)) row += "   (no paintTime field here)";
              out.push(row);
            });
            document.getElementById("pt-out").textContent = out.join("\n");
          });
        }

        // ── resource timing contentType ──
        var ctGo = document.getElementById("ct-go");
        if (ctGo) {
          ctGo.addEventListener("click", function () {
            var rs = performance.getEntriesByType("resource");
            if (!rs.length) { document.getElementById("ct-out").textContent = "No resource entries."; return; }
            var hasCT = "contentType" in rs[0];
            var groups = {};
            rs.forEach(function (r) {
              var k = hasCT ? (r.contentType || "(none reported)") : (r.initiatorType || "(unknown)");
              groups[k] = (groups[k] || 0) + 1;
            });
            var head = hasCT
              ? "Grouped by contentType (" + rs.length + " resources):"
              : "No contentType field here, so this falls back to\ninitiatorType (" + rs.length + " resources):";
            document.getElementById("ct-out").textContent = head + "\n\n" +
              Object.keys(groups).sort().map(function (k) { return "  " + k + "  ×" + groups[k]; }).join("\n");
          });
        }
      })();
    