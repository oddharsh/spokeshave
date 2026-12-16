
      // moveBefore reparent demo + Local Font Access enumeration.
      (function () {
        var go = document.getElementById("mb-go"), frame = document.getElementById("mb-frame"),
            a = document.getElementById("mb-a"), b = document.getElementById("mb-b");
        if (go && frame && a && b) {
          a.appendChild(frame);
          var inTray = a;
          go.addEventListener("click", function () {
            var dest = inTray === a ? b : a;
            if (typeof dest.moveBefore === "function") { try { dest.moveBefore(frame, null); } catch (e) { dest.appendChild(frame); } }
            else dest.appendChild(frame);
            inTray = dest;
          });
        }
        var lf = document.getElementById("lf-go"), lfout = document.getElementById("lf-out");
        if (lf && lfout) lf.addEventListener("click", async function () {
          if (!("queryLocalFonts" in window)) { lfout.textContent = "queryLocalFonts() isn't available in this browser (Chrome desktop only)."; return; }
          lf.disabled = true; lfout.textContent = "asking the OS…";
          try {
            var fonts = await window.queryLocalFonts();
            var fams = new Set(fonts.map(function (f) { return f.family; }));
            var want = ["Verdana", "Tahoma", "Trebuchet MS", "Courier New"];
            var have = want.filter(function (n) { return fams.has(n); });
            lfout.textContent = fonts.length + " local fonts · the site's stacks present: " + (have.join(", ") || "none");
          } catch (e) { lfout.textContent = "blocked or denied: " + (e && e.message || e); }
          finally { lf.disabled = false; }
        });
      })();
    