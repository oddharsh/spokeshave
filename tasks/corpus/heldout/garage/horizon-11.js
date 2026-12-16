
      /* Demos for the 2026-08-10 sweep batch. Same discipline as the batch above:
         a browser missing the feature reads WHY, and nothing throws. */
      (function () {
        // animation-trigger: report the value grammar rather than the property name.
        var at = document.getElementById("s8-at-out");
        if (at) {
          var vals = ["none", "view()", "view() alternate", "scroll()", "once", "repeat"];
          var lines = vals.map(function (v) {
            var ok = false;
            try { ok = CSS.supports("animation-trigger", v); } catch (e) {}
            return "  animation-trigger: " + v + new Array(Math.max(1, 20 - v.length)).join(" ") + (ok ? "accepted" : "rejected");
          });
          var longhands = ["animation-trigger-behavior: alternate", "animation-trigger-timeline: view()"].map(function (d) {
            var ok = false;
            try { ok = CSS.supports(d); } catch (e) {}
            return "  " + d + "   " + (ok ? "accepted" : "rejected");
          });
          at.textContent = ["CSS.supports() in this browser:", ""].concat(lines, [""], longhands).join("\n");
        }

        var go = document.getElementById("s8-sp-go");
        if (!go) return;
        var out = document.getElementById("s8-sp-out");
        go.addEventListener("click", function () {
          var probe = document.createElement("div");
          var ret;
          try { ret = probe.scrollIntoView({ behavior: "smooth", block: "nearest" }); } catch (e) { ret = e; }
          var isPromise = ret && typeof ret.then === "function";
          var lines = [
            "el.scrollIntoView({behavior:'smooth'}) returned:",
            "  " + (isPromise ? "a Promise  (Chrome 150+)" : String(ret) + "   (the legacy void return)"),
            ""
          ];
          if (isPromise) {
            lines.push("so the call site is one line:");
            lines.push("  await el.scrollIntoView({behavior:'smooth'}); el.focus();");
          } else {
            lines.push("so the call site is still the scrollend dance:");
            lines.push("  el.scrollIntoView({behavior:'smooth'});");
            lines.push("  var t = setTimeout(done, 600);            // because scrollend");
            lines.push("  addEventListener('scrollend', function () {  // never fires when");
            lines.push("    clearTimeout(t); done();                   // already in view");
            lines.push("  }, {once: true});");
          }
          out.textContent = lines.join("\n");
        });
      })();
    