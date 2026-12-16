
      (function () {
        var c = document.getElementById("metrics-canvas"), out = document.getElementById("metrics-output"), ctx = c.getContext("2d");
        if (!ctx) { out.textContent = "Canvas is unavailable here."; return; }
        ctx.font = "24px Tahoma, sans-serif";
        ctx.fillText("My Documents", 20, 38);
        var metrics = ctx.measureText("My Documents");
        if (typeof metrics.getIndexFromOffset !== "function") { out.textContent = "Enhanced TextMetrics is unavailable in this browser."; return; }
        out.textContent = "Click the text to inspect its offset.";
        c.addEventListener("click", function (event) {
          var rect = c.getBoundingClientRect(), x = (event.clientX - rect.left) * c.width / rect.width - 20;
          out.textContent = "Text offset: " + metrics.getIndexFromOffset(x) + " (UTF-16 code units).";
        });
      })();
      