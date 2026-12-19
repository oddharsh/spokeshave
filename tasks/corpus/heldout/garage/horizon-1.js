
/* Decide feature support BEFORE first paint so unsupported cards never shift layout. */
window.__horizonCaps = (() => {
  const sup = (fn) => { try { return !!fn(); } catch { return false; } };
  const cs = (q) => CSS.supports(q);
  const peHas = (t) => typeof PerformanceObserver !== "undefined" && Array.isArray(PerformanceObserver.supportedEntryTypes) && PerformanceObserver.supportedEntryTypes.includes(t);
  const CSS_PROBES = {
    "text-box-trim": "text-box-trim: trim-both",
    "contrast-color": "color: contrast-color(red)",
    "scroll-driven": "animation-timeline: scroll()",
    "field-sizing": "field-sizing: content",
    "corner-shape": ["corner-shape: squircle", "corner-shape: superellipse(1)"],
    "interpolate-size": "interpolate-size: allow-keywords",
    "css-carousel": "scroll-marker-group: after",
    "accent-color": "color: AccentColor",
    "caret-shape": "caret-shape: block",
    "search-text": "selector(::search-text)",
    "revert-rule": "color: revert-rule",
    "attr-type": "height: attr(data-h type(<length>), 8px)",
    "text-decoration-inset": "text-decoration-inset: 4px",
    "animation-trigger": "animation-trigger: view()",
    "alpha-function": "color: alpha(from red / 50%)",
    "color-mix-variadic": "color: color-mix(in oklch, red, blue, green)",
    "font-width": "font-width: condensed",
    "overflow-anchor": "overflow-anchor: none",
    "typed-arithmetic": "opacity: calc(1px / 2px)",
    "navigation-source": "selector(:navigation-source)",
    "relative-color": "color: rgb(from white r g b)",
    "starting-style": "transition-behavior: allow-discrete",
    "light-dark": "color: light-dark(#000, #fff)",
    "css-if": ["top: calc(sibling-index() * 1px)", "width: if(style(--x: 1): 1px; else: 2px)"],
    "scroll-state": "container-type: scroll-state",
    "reading-flow": ["reading-flow: flex-visual", "reading-order: 1"],
    "css-shape": "clip-path: shape(from 0 0, line to 10px 10px)",
    "text-wrap-pretty": "text-wrap: pretty",
    "background-clip-border-area": "background-clip: border-area",
    "css-random": "width: random(1px, 2px)",
    "gap-decorations": ["row-rule: 1px solid red", "row-rule-style: solid"],
    "border-shape": "border-shape: circle(50%)",
    "heading-pseudo": "selector(:heading)",
    "stretch-sizing": "width: stretch",
    "wk-scrollbar": "selector(::-webkit-scrollbar)",
    "media-pseudo": "selector(:playing)",
    "crisp-edges": "image-rendering: crisp-edges",
    "skip-ink-all": "text-decoration-skip-ink: all",
    "margin-trim": "margin-trim: block",
    "supports-at-rule": "at-rule(@container)",
    "window-drag": "window-drag: move",
    "inherit-fn": "color: inherit(--x)",
    "ident-fn": 'animation-name: ident("a" 1)',
    "baseline-source": "baseline-source: last",
    "filter-fn": "background-image: filter(linear-gradient(transparent, transparent), grayscale(1))",
    "symbols-fn": 'list-style-type: symbols(cyclic "*")',
    "snap-pair": ["scroll-snap-type: pair", "scroll-snap-type: pair mandatory"],
    "polygon-round": "clip-path: polygon(round 20px, 0 0, 100% 0, 0 100%)",
    "box-decoration-break": "box-decoration-break: clone",
    "object-view-box": "object-view-box: inset(10%)",
    "line-clamp": "line-clamp: 3",
    "text-size-adjust": "text-size-adjust: none",
    "flex-wrap-balance": "flex-wrap: balance",
    "host-has": "selector(:host(:has(a)))",
    "anchored-cq": "container-type: anchored",
    "has-slotted": "selector(:has-slotted)",
    "link-params": "link-parameters: none",
    "frame-sizing": "frame-sizing: content-height",
  };
  const WIN_PROBES = {
    "xslt": "XSLTProcessor",
    "css-scope": "CSSScopeRule",
    "hidden-until-found": "onbeforematch",
    "model": "HTMLModelElement",
    "close-watcher": "CloseWatcher",
    "doc-pip": "documentPictureInPicture",
    "css-function": "CSSFunctionRule",
    "webtransport": "WebTransport",
    "local-fonts": "queryLocalFonts",
    "counter-style": "CSSCounterStyleRule",
    "pseudo-api": "CSSPseudoElement",
    "snap-events": "onscrollsnapchange",
    "trusted-types": "trustedTypes",
    "js-profiler": "Profiler",
    "menu-elements": "HTMLMenuBarElement",
    "idle-callback": "requestIdleCallback",
    "layout-shift": "LayoutShift",
    "contact-picker": "ContactsManager",
    "webvtt": "VTTCue",
    "webcodecs": "VideoEncoder",
  };
  const NAV_PROBES = { "webgpu": "gpu", "cpu-performance": "cpuPerformance", "device-posture": "devicePosture", "webusb": "usb" };
  const checks = {
    "jpeg-xl": function () { return (false); },
    "route-matching": function () { return (false); },
    "import-retry": function () { return (false); },
    "sizes-auto": function () { return (false); },
    "import-text": function () { return (false); },
    "pq-webcrypto": function () { return (false); },
    "http-query": function () { return (false); },
    "spec-measure": function () { return (false); },
    "interestfor": () => "interestForElement" in HTMLAnchorElement.prototype,
    "anchor-positioning": () => cs("anchor-name: --a") && cs("position-anchor: --a"),
    "popover-hint": () => { const d = document.createElement("div"); d.popover = "hint"; return d.popover === "hint"; },
    "view-transitions": () => typeof document.startViewTransition === "function",
    "scheduler-yield": () => !!(window.scheduler && typeof scheduler.yield === "function"),
    "html-in-canvas": () => !!(window.CanvasRenderingContext2D && "drawElementImage" in CanvasRenderingContext2D.prototype),
    "masonry": () => {
      if (["grid-template-rows: masonry", "grid-template-columns: masonry", "masonry-template-tracks: 1fr", "item-pack: balance", "display: masonry", "display: grid-lanes"].some(cs)) return true;
      const p = document.createElement("div");
      p.style.display = "grid";
      if ((p.style.gridTemplateRows = "masonry", p.style.gridTemplateRows === "masonry")) return true;
      p.style.gridTemplateRows = "";
      if ((p.style.gridTemplateColumns = "masonry", p.style.gridTemplateColumns === "masonry")) return true;
      return (p.style.display = "masonry", p.style.display === "masonry");
    },
    "hdr-agtm": () => cs("(dynamic-range: high)") && matchMedia("(dynamic-range: high)").matches,
    "scroll-promise": () => { const r = document.createElement("div").scrollIntoView({ behavior: "smooth", block: "nearest" }); return !!(r && typeof r.then === "function"); },
    "invoker-commands": () => "commandForElement" in HTMLButtonElement.prototype,
    "custom-highlight": () => "highlights" in CSS && typeof Highlight !== "undefined",
    "details-name": () => "name" in HTMLDetailsElement.prototype,
    "at-property": () => "registerProperty" in CSS,
    "dsd": () => "shadowRootMode" in HTMLTemplateElement.prototype,
    "switch-control": () => "switch" in document.createElement("input"),
    "temporal": () => typeof Temporal !== "undefined",
    "move-before": () => "moveBefore" in Element.prototype,
    "cross-doc-vt": () => "startViewTransition" in document,
    "sw-static-routing": () => typeof InstallEvent !== "undefined" && "addRoutes" in InstallEvent.prototype,
    "text-fit": () => cs("text-fit: scale-inline") || "textFit" in document.documentElement.style,
    "speculation-rules": () => typeof HTMLScriptElement !== "undefined" && HTMLScriptElement.supports && HTMLScriptElement.supports("speculationrules"),
    "reference-target": () => typeof ShadowRoot !== "undefined" && "referenceTarget" in ShadowRoot.prototype,
    "scoped-registries": () => typeof CustomElementRegistry !== "undefined" && !!new CustomElementRegistry(),
    "wasm-jspi": () => typeof WebAssembly !== "undefined" && typeof WebAssembly.Suspending === "function",
    "container-timing": () => peHas("container"),
    "loaf": () => peHas("long-animation-frame"),
    "soft-nav": () => peHas("soft-navigation"),
    "sanitizer": () => typeof Element !== "undefined" && "setHTML" in Element.prototype,
    "tc39-trio": () => typeof Math.sumPrecise === "function" && typeof Map.prototype.getOrInsert === "function" && typeof Iterator !== "undefined" && typeof Iterator.concat === "function",
    "using-decl": () => typeof DisposableStack === "function" && typeof Symbol.dispose === "symbol",
    "iter-2027": () => typeof Iterator !== "undefined" && typeof Iterator.zip === "function",
    "focus-visible-opt": () => { let seen = false; document.createElement("button").focus({ get focusVisible() { seen = true; return false; } }); return seen; },
    "paint-time": () => { const e = performance.getEntriesByType("paint")[0]; return !!(e && "paintTime" in e); },
    "content-type-rt": () => { const e = performance.getEntriesByType("resource")[0]; return !!(e && "contentType" in e); },
    "viewport-segments": () => !!(window.viewport && "segments" in window.viewport),
    "is-builtins": () => document.createElement("button", { is: "x-probe" }).outerHTML.includes("is="),
    "input-week": () => { const i = document.createElement("input"); i.type = "week"; return i.type === "week"; },
    "brotli-stream": () => (new CompressionStream("brotli"), true),
    "bfcache-reasons": () => "PerformanceNavigationTiming" in window && "notRestoredReasons" in PerformanceNavigationTiming.prototype,
    "opaque-range": () => "OpaqueRange" in window && "createValueRange" in HTMLTextAreaElement.prototype,
    "iframe-media-pause": () => !!(document.featurePolicy && document.featurePolicy.features().includes("media-playback-while-not-visible")),
    "media-toggles": () => "mediaSession" in navigator && (navigator.mediaSession.setActionHandler("togglecamera", null), true),
    "aria-notify": () => "ariaNotify" in document,
    // Both keywords, since WebKit parses neither and the chip reports the pair.
    "svg-targeted": () => cs("fill: context-fill") && cs("fill: context-stroke"),
  };
  for (const [k, q] of Object.entries(CSS_PROBES)) checks[k] = Array.isArray(q) ? () => q.some(cs) : () => cs(q);
  for (const [k, p] of Object.entries(WIN_PROBES)) checks[k] = () => p in window;
  for (const [k, p] of Object.entries(NAV_PROBES)) checks[k] = () => p in navigator;

  const state = {};
  const rules = [];
  for (const [k, fn] of Object.entries(checks)) {
    state[k] = sup(fn);
    if (!state[k]) rules.push('.demo[data-cap="' + k + '"] .unsupported,.demo[data-cap="' + k + '"] .hic-fail{display:block}');
  }
  if (rules.length) {
    const s = document.createElement("style");
    s.textContent = rules.join("");
    document.head.appendChild(s);
  }
  return { sup, checks, state };
})();
