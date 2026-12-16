
      /* Interop 2027 index: one live probe per row. A "cap:" entry reuses the
         card's own probe from the head, so a row and its card can't disagree.
         Rows with no entry have no honest synchronous probe and read n/a. */
      (function () {
        var caps = (window.__horizonCaps && window.__horizonCaps.state) || {};
        var probes = {
          1471: function () { return "streamHTML" in Element.prototype; },
          1469: "cap:svg-targeted",
          1468: "cap:iframe-media-pause",
          1467: "cap:brotli-stream",
          1465: "cap:trusted-types",
          1462: "cap:contact-picker",
          1460: function () { return CSS.supports("order: sibling-index()"); },
          1453: "cap:inherit-fn",
          1452: "cap:ident-fn",
          1450: "cap:baseline-source",
          1449: "cap:filter-fn",
          1447: "cap:webvtt",
          1446: "cap:counter-style",
          1445: "cap:masonry",
          1444: "cap:margin-trim",
          1443: "cap:frame-sizing",
          1440: "cap:viewport-segments",
          1439: "cap:device-posture",
          1438: "cap:snap-pair",
          1434: "cap:supports-at-rule",
          1433: function () { return CSS.supports("timeline-trigger: none"); },
          1432: "cap:symbols-fn",
          1430: function () { return "install" in navigator; },
          1429: "cap:js-profiler",
          1428: "cap:media-toggles",
          1419: function () { return "startViewTransition" in Element.prototype; },
          1418: "cap:polygon-round",
          1416: function () { return "appendHTML" in Element.prototype; },
          1413: "cap:scheduler-yield",
          1412: function () { return "headingOffset" in HTMLElement.prototype; },
          1406: "cap:css-carousel",
          1405: "cap:input-week",
          1403: function () { return CSS.supports("color: random-item(--x, red, blue)") || CSS.supports("color: random-item(--x; red; blue)"); },
          1401: "cap:opaque-range",
          1398: "cap:idle-callback",
          1397: "cap:bfcache-reasons",
          1395: "cap:host-has",
          1391: "cap:box-decoration-break",
          1387: "cap:aria-notify",
          1385: "cap:object-view-box",
          1384: function () { return CSS.supports("transition-behavior: allow-discrete"); },
          1381: "cap:temporal",
          1379: "cap:line-clamp",
          1378: "cap:webcodecs",
          1374: "cap:gap-decorations",
          1373: "cap:interpolate-size",
          1372: "cap:loaf",
          1371: "cap:border-shape",
          1368: "cap:corner-shape",
          1364: "cap:scroll-state",
          1363: "cap:anchored-cq",
          1361: "cap:accent-color",
          1358: "cap:interestfor",
          1357: "cap:css-function",
          1356: "cap:has-slotted",
          1355: "cap:move-before",
          1354: "cap:css-random",
          1353: "cap:text-size-adjust",
          1352: "cap:layout-shift",
          1350: "cap:flex-wrap-balance",
          1349: "cap:reading-flow",
          1347: "cap:pseudo-api",
          1346: "cap:link-params",
          1345: "cap:snap-events",
          1343: "cap:css-if",
          1342: "cap:is-builtins",
          1336: "cap:sanitizer",
          1335: "cap:speculation-rules",
          1333: "cap:reference-target",
          1331: "cap:webusb",
        };
        var cells = document.querySelectorAll("td[data-i27]");
        for (var i = 0; i < cells.length; i++) {
          var p = probes[cells[i].getAttribute("data-i27")];
          var v = null;
          if (typeof p === "string") v = p.slice(4) in caps ? caps[p.slice(4)] : null;
          else if (p) { try { v = !!p(); } catch (e) { v = false; } }
          cells[i].textContent = v === null ? "n/a" : v ? "✓ yes" : "✗ no";
          if (v !== null) cells[i].className += v ? " i27-y" : " i27-n";
        }
      })();
    