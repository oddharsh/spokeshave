
      // CloseWatcher demo (graceful Esc fallback) + Document PiP + Temporal readout.
      (function () {
        // ── CloseWatcher ──
        var cwOpen = document.getElementById("cw-open"),
            cwPanel = document.getElementById("cw-panel"),
            cwClose = document.getElementById("cw-close"),
            cwWatcher = null,
            hasCW = ("CloseWatcher" in window);
        function cwShow() {
          if (!cwPanel) return;
          cwPanel.hidden = false;
          if (hasCW) { try { cwWatcher = new CloseWatcher(); cwWatcher.onclose = cwHide; } catch (e) {} }
        }
        function cwHide() {
          if (!cwPanel) return;
          cwPanel.hidden = true;
          if (cwWatcher) { try { cwWatcher.destroy(); } catch (e) {} cwWatcher = null; }
        }
        if (cwOpen) cwOpen.addEventListener("click", cwShow);
        if (cwClose) cwClose.addEventListener("click", cwHide);
        // fallback only where CloseWatcher is absent (else it handles Esc itself)
        if (!hasCW) document.addEventListener("keydown", function (e) {
          if (e.key === "Escape" && cwPanel && !cwPanel.hidden) cwHide();
        });

        // ── Document Picture-in-Picture ──
        var pipBtn = document.getElementById("pip-btn"),
            pipContent = document.getElementById("pip-content");
        if (pipBtn && pipContent) {
          if (!("documentPictureInPicture" in window)) {
            pipBtn.disabled = true; pipBtn.textContent = "Document PiP unsupported";
          } else {
            pipBtn.addEventListener("click", function () {
              documentPictureInPicture.requestWindow({ width: 320, height: 170 }).then(function (pip) {
                // clone page styles so the popped node looks identical
                Array.prototype.forEach.call(document.styleSheets, function (ss) {
                  try {
                    var css = Array.prototype.map.call(ss.cssRules, function (r) { return r.cssText; }).join("");
                    var st = pip.document.createElement("style"); st.textContent = css; pip.document.head.appendChild(st);
                  } catch (e) { /* cross-origin sheet, skip */ }
                });
                var holder = document.createComment("pip-placeholder");
                pipContent.replaceWith(holder);
                pip.document.body.style.margin = "10px";
                pip.document.body.appendChild(pipContent);
                pip.addEventListener("pagehide", function () { holder.replaceWith(pipContent); });
              }).catch(function () {});
            });
          }
        }

        // ── Temporal ──
        var tmp = document.getElementById("tmp-out");
        if (tmp) {
          if (typeof Temporal === "undefined") {
            tmp.textContent = "Temporal isn't available in this browser yet.";
          } else {
            try {
              var z = Temporal.Now.zonedDateTimeISO();
              tmp.textContent = z.toString() + "\n" + z.timeZoneId + " · " + z.calendarId;
            } catch (e) { tmp.textContent = "Temporal present but threw: " + e; }
          }
        }
      })();
    