
    (() => {
      // Only ever finds tiles when the island failed: on success the fragment
      // replaced them with live-URL tiles that need no promotion. That is the
      // fallback path. The grid is never empty.
      const boot = () => {
        for (const image of document.querySelectorAll(".photos img[data-photo-deferred][data-src]")) {
          // srcset and sizes go on BEFORE src. The browser selects a candidate
          // when the source set changes, so setting src first makes it commit to
          // that URL and only then re-evaluate, which is a wasted request on the
          // 1x displays this tier exists for.
          if (image.dataset.srcset) {
            image.sizes = "184px";
            image.srcset = image.dataset.srcset;
            image.removeAttribute("data-srcset");
          }
          image.src = image.dataset.src;
          image.removeAttribute("data-src");
          image.removeAttribute("data-photo-deferred");
        }
      };

      // AVIF DECODE REPAIR, for engines that fetch a tile happily and cannot
      // decode it. Measured 2026-08-12 against Kitesurf, Cloudflare's agent
      // browser: all twelve tiles returned HTTP 200 and every one failed, so the
      // grid was twelve blank squares to any agent that renders this page.
      //
      // Every tile names ONE url on purpose (see lib/photo-grid.js: a <picture>
      // here had its JPEG fallback instantiated over and over as the cursor
      // crossed the grid). That decision is untouched. This is the recovery
      // path, and it costs a browser that CAN decode AVIF exactly nothing,
      // because `error` never fires there.
      //
      // The stem is read back out of the failing url rather than shipped in a
      // data-* attribute, so the repair adds no bytes to any tile. The tier
      // suffixes are spelled out rather than matched as `-\d+` because a stem may
      // legitimately end in a dash and digits, and we mint exactly two.
      // /images/<stem>.jpg then 301s to the hashed JPEG, which is a hop this path
      // can afford and the fast path never takes.
      document.querySelector(".photos")?.addEventListener("error", (event) => {
        const image = event.target;
        if (!(image instanceof HTMLImageElement) || image.dataset.jpgTried) return;
        const stem = /\/i\/([^/]+?)(?:-(?:200|400))?\.[0-9a-f]{8}\.avif(?:$|\?)/.exec(image.src);
        if (!stem) return;
        image.dataset.jpgTried = "1";
        // srcset BEATS src, so assigning src alone would leave the browser
        // re-picking the AVIF candidate it just failed to decode and the repair
        // would silently do nothing. Clear the source set first, then recover.
        image.removeAttribute("srcset");
        image.removeAttribute("sizes");
        image.src = "/images/" + stem[1] + ".jpg";
      }, true);   // capture: `error` on an <img> does not bubble

      // The swap itself is the site's one island script (lib/island.ts), below
      // the playlist: it fetches data-island, requires the x-island marker, and
      // sets data-state to "live" or "failed". A failure keeps the baked twelve,
      // and this is where their deferred URLs are promoted so they load.
      const section = document.querySelector(".photos");
      if (section) {
        new MutationObserver(() => {
          if (section.getAttribute("data-state") === "failed") boot();
        }).observe(section, { attributes: true, attributeFilter: ["data-state"] });
      }
    })();
    