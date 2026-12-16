
    (() => {
      const tip = document.getElementById("xp-tooltip");
      if (!tip || !window.matchMedia ||
          window.matchMedia("(hover: none)").matches ||
          window.matchMedia("(pointer: coarse)").matches) return;

      const TARGETS = ".np-artist-link, .photos a, .np-list li[data-track-title], .car-link";
      let modulePromise = null;
      let pending = null;

      const targetFor = (node) => node?.closest?.(TARGETS) || null;
      const load = () => {
        if (modulePromise) return modulePromise;
        // hoist.js is tooltip.js's one static import, so the parser can't
        // discover it until tooltip.js has already landed: a cache-off Chrome
        // capture had tooltip.js finishing at 241ms and hoist.js only STARTING
        // at 272ms, the single serialized fetch on the page. Kicking it off
        // here runs the two in parallel instead. Deliberately NOT a
        // <link rel="modulepreload"> in <head>: that would fetch the hover
        // engine for coarse-pointer visitors, who return above and are the
        // whole reason this loader is gated. The result is unused on purpose,
        // since the import cache is what tooltip.js's own import hits.
        import("/hoist.js").catch(() => {});
        const sheet = document.createElement("link");
        sheet.rel = "stylesheet";
        sheet.href = "/tooltip.css";
        const styles = new Promise((resolve, reject) => {
          sheet.onload = resolve;
          sheet.onerror = () => reject(new Error("Tooltip styles failed"));
        });
        document.head.appendChild(sheet);
        modulePromise = Promise.all([styles, import("/tooltip.js")]).then((loaded) => {
          const mod = loaded[1];
          mod.start(pending);
          pending = null;
          return mod;
        }).catch(() => {
          sheet.remove();
          modulePromise = null;
          pending = null;
          return null;
        });
        return modulePromise;
      };

      // Capture the current pointer before the module arrives. start() replays
      // it, so a genuinely cold first hover follows the same path as later ones.
      document.addEventListener("pointerover", (e) => {
        const target = targetFor(e.target);
        if (!target) return;
        pending = { target, clientX: e.clientX, clientY: e.clientY };
        load();
      }, { passive: true });
      document.addEventListener("pointerout", (e) => {
        if (!pending) return;
        const from = targetFor(e.target);
        const to = targetFor(e.relatedTarget);
        if (from === pending.target && to !== from) pending = null;
      }, { passive: true });
      document.addEventListener("focusin", (e) => {
        const target = targetFor(e.target);
        if (!target) return;
        pending = { target, focus: true };
        load();
      }, { passive: true });

    })();
    