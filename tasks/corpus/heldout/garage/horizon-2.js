
      (function () {
        var btn = document.getElementById("vt-toggle");
        var panel = document.getElementById("vt-panel");
        if (!btn || !panel) return;
        var states = [
          { cls: "a", title: "My&nbsp;Documents", sub: "folder view, click toggle to swap" },
          { cls: "b", title: "Recycle&nbsp;Bin",  sub: "empty, same panel, morphed in" }
        ];
        var i = 0;
        function render() {
          i = i ^ 1;
          var s = states[i];
          panel.className = "vt-panel " + s.cls;
          panel.innerHTML = '<span class="vt-card">' + s.title +
            '<span class="sub">' + s.sub + '</span></span>';
        }
        btn.addEventListener("click", function () {
          // progressive enhancement: morph if supported, else swap instantly.
          if (typeof document.startViewTransition === "function") {
            document.startViewTransition(render);
          } else {
            render();
          }
        });
      })();
      