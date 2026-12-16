
      // cpuPerformance readout: a plain synchronous property read, so no probe
      // dance. 0 means the browser has the API but declined to classify.
      (function () {
        var out = document.getElementById("cpu-out");
        if (!out) return;
        if (!("cpuPerformance" in navigator)) {
          out.textContent = "navigator.cpuPerformance is not available in this browser.";
          return;
        }
        var t = navigator.cpuPerformance;
        var names = { 0: "unknown (the browser declined to classify)", 1: "1 · low", 2: "2 · mid", 3: "3 · high", 4: "4 · fastest" };
        out.textContent = "navigator.cpuPerformance = " + t + "  →  " + (names[t] || "unrecognised tier");
      })();
    