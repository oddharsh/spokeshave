
      (function () {
        var c = document.getElementById("hic-canvas");
        if (!c || !c.getContext) return;
        var ctx = c.getContext("2d"), el = document.getElementById("hic-source");
        if (!ctx) return;
        var draw = typeof ctx.drawElementImage === "function";
        var LW = 320, LH = 120;
        function fit() {
          var dpr = Math.min(window.devicePixelRatio || 1, 2), cssW = c.clientWidth || LW;
          var scale = cssW / LW * dpr;
          var width = Math.round(LW * scale), height = Math.round(LH * scale);
          if (c.width !== width || c.height !== height) { c.width = width; c.height = height; }
          ctx.setTransform(scale, 0, 0, scale, 0, 0);
        }
        function render() {
          fit();
          if (ctx && draw && el) {
            try {
              ctx.clearRect(0, 0, LW, LH);
              ctx.save(); ctx.translate(20, 14);
              ctx.transform(1, 0.06, -0.10, 1, 0, 0);   // slight skew
              ctx.drawElementImage(el, 0, 0); ctx.restore(); return;
            } catch (e) { ctx.restore(); }
          }
          // unavailable here -> honest placeholder, not a confusing blank box
          ctx.fillStyle = "#f3f4f8"; ctx.fillRect(0, 0, LW, LH);
          ctx.fillStyle = "#7a808c"; ctx.textAlign = "center";
          ctx.font = "11px Tahoma, sans-serif";
          ctx.fillText("ctx.drawElementImage() unavailable", LW / 2, LH / 2 - 6);
          ctx.fillText("Try a browser that supports it", LW / 2, LH / 2 + 12);
        }
        c.addEventListener("paint", render);
        render();
        window.addEventListener("resize", render);
      })();
      