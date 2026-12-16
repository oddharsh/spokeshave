
/* Decide feature support BEFORE first paint.
   Each demo card ships its fallback note (.unsupported / .hic-fail) as
   display:none, revealed by adding .no-support. That flag used to be set by the
   big script at the END of this 3600-line body, long after Chrome had painted,
   so every unsupported card suddenly grew by a paragraph and shoved the rest of
   the page down. Lighthouse measured CLS 0.26, the worst on the site.
   Running the DOM-free probes up here and emitting the matching display rules
   before the body parses means the notes are already correct on the first paint.
   base-select needs a real element, so it stays in the late pass below. */
window.__horizonCaps = (function () {
  var sup = function (fn) { try { return !!fn(); } catch (e) { return false; } };
    var checks = {
      "text-box-trim": function () { return CSS.supports("text-box-trim: trim-both"); },
      "contrast-color": function () { return CSS.supports("color: contrast-color(red)"); },
      "interestfor": function () { return "interestForElement" in HTMLAnchorElement.prototype; },
      "anchor-positioning": function () { return (CSS.supports('anchor-name: --a') && CSS.supports('position-anchor: --a')); },
      "scroll-driven": function () { return (CSS.supports('animation-timeline: scroll()')); },
      "popover-hint": function () { return ((function(){var d=document.createElement('div');try{d.popover='hint';return d.popover==='hint';}catch(e){return false;}})()); },
      "field-sizing": function () { return (CSS.supports('field-sizing: content')); },
      "view-transitions": function () { return (typeof document.startViewTransition === "function"); },
      "corner-shape": function () { return (CSS.supports('corner-shape: squircle') || CSS.supports('corner-shape: superellipse(1)')); },
      "interpolate-size": function () { return (CSS.supports('interpolate-size: allow-keywords')); },
      "scheduler-yield": function () { return (!!(window.scheduler && typeof scheduler.yield === "function")); },
      "html-in-canvas": function () { return (!!(window.CanvasRenderingContext2D && CanvasRenderingContext2D.prototype && 'drawElementImage' in CanvasRenderingContext2D.prototype)); },
      "masonry": function () {
        // CSS.supports() can return false even when the feature IS live (Chrome
        // Canary "Grid Lanes" flag gates the value via a different path than
        // CSS.supports). DOM-style probe: assign + read back to confirm acceptance.
        if (CSS.supports('grid-template-rows: masonry') || CSS.supports('grid-template-columns: masonry')) return true;
        if (CSS.supports('masonry-template-tracks: 1fr') || CSS.supports('item-pack: balance')) return true;
        if (CSS.supports('display: masonry')) return true;
        if (CSS.supports('display: grid-lanes')) return true;  // Safari 26 shipped this syntax
        try {
          var p = document.createElement('div');
          p.style.display = 'grid';
          p.style.gridTemplateRows = 'masonry';
          if (p.style.gridTemplateRows === 'masonry') return true;
          p.style.gridTemplateRows = '';
          p.style.gridTemplateColumns = 'masonry';
          if (p.style.gridTemplateColumns === 'masonry') return true;
          p.style.display = 'masonry';
          if (p.style.display === 'masonry') return true;
        } catch (e) {}
        return false;
      },
      "jpeg-xl": function () { return (false); },
      "hdr-agtm": function () { return (CSS.supports('(dynamic-range: high)') && matchMedia('(dynamic-range: high)').matches); },
      "route-matching": function () { return (false); },
      "css-carousel": function () { return CSS.supports("scroll-marker-group: after"); },
      /* 2026-08-10 batch. scroll-promise is the only one without a pure CSS.supports
         answer: scrollIntoView() exists everywhere, so presence proves nothing. It is
         probed by CALLING it on a detached node, which has no scroll box and therefore
         cannot move the page, and reading whether the return value is thenable. */
      "accent-color": function () { return CSS.supports("color: AccentColor"); },
      "caret-shape": function () { return CSS.supports("caret-shape: block"); },
      "search-text": function () { return CSS.supports("selector(::search-text)"); },
      "revert-rule": function () { return CSS.supports("color: revert-rule"); },
      "attr-type": function () { return CSS.supports("height: attr(data-h type(<length>), 8px)"); },
      "text-decoration-inset": function () { return CSS.supports("text-decoration-inset: 4px"); },
      "animation-trigger": function () { return CSS.supports("animation-trigger: view()"); },
      "scroll-promise": function () {
        try {
          var r = document.createElement("div").scrollIntoView({ behavior: "smooth", block: "nearest" });
          return !!(r && typeof r.then === "function");
        } catch (e) { return false; }
      },
      "xslt": function () { return ("XSLTProcessor" in window); },
      // ── added 2026-09-15, the three partial-engine rows of a cssdb cross-check ──
      "alpha-function": function () { return CSS.supports("color: alpha(from red / 50%)"); },
      "color-mix-variadic": function () { return CSS.supports("color: color-mix(in oklch, red, blue, green)"); },
      "font-width": function () { return CSS.supports("font-width: condensed"); },
      "overflow-anchor": function () { return CSS.supports("overflow-anchor: none"); },
      // Only an engine where a length over a length yields a number accepts this for opacity.
      "typed-arithmetic": function () { return CSS.supports("opacity: calc(1px / 2px)"); },
      // No synchronous probe: telling needs a failed module load and a second import().
      "import-retry": function () { return (false); },
      "navigation-source": function () { return CSS.supports("selector(:navigation-source)"); },
      "invoker-commands": function () { return ("commandForElement" in HTMLButtonElement.prototype); },
      "css-scope": function () { return ("CSSScopeRule" in window); },
      "custom-highlight": function () { return (("highlights" in CSS) && (typeof Highlight !== "undefined")); },
      "hidden-until-found": function () { return ("onbeforematch" in window); },
      "details-name": function () { return ("name" in HTMLDetailsElement.prototype); },
      "relative-color": function () { return CSS.supports("color: rgb(from white r g b)"); },
      "at-property": function () { return ("registerProperty" in CSS); },
      "starting-style": function () { return CSS.supports("transition-behavior: allow-discrete"); },
      "light-dark": function () { return CSS.supports("color: light-dark(#000, #fff)"); },
      "dsd": function () { return ("shadowRootMode" in HTMLTemplateElement.prototype); },
      "model": function () { return ("HTMLModelElement" in window); },
      "close-watcher": function () { return ("CloseWatcher" in window); },
      "switch-control": function () { return ("switch" in document.createElement("input")); },
      "css-if": function () { return (CSS.supports("top: calc(sibling-index() * 1px)") || CSS.supports("width: if(style(--x: 1): 1px; else: 2px)")); },
      "scroll-state": function () { return CSS.supports("container-type: scroll-state"); },
      "reading-flow": function () { return (CSS.supports("reading-flow: flex-visual") || CSS.supports("reading-order: 1")); },
      "doc-pip": function () { return ("documentPictureInPicture" in window); },
      "temporal": function () { return (typeof Temporal !== "undefined"); },
      "move-before": function () { return ("moveBefore" in Element.prototype); },
      "cross-doc-vt": function () { return ("startViewTransition" in document); },
      "css-shape": function () { return CSS.supports("clip-path: shape(from 0 0, line to 10px 10px)"); },
      "text-wrap-pretty": function () { return CSS.supports("text-wrap: pretty"); },
      "css-function": function () { return ("CSSFunctionRule" in window); },
      "webtransport": function () { return ("WebTransport" in window); },
      "sw-static-routing": function () { return (typeof InstallEvent !== "undefined" && "addRoutes" in InstallEvent.prototype); },
      "local-fonts": function () { return ("queryLocalFonts" in window); },
      "webgpu": function () { return ("gpu" in navigator); },
      "background-clip-border-area": function () { return CSS.supports("background-clip: border-area"); },
      "text-fit": function () { return (CSS.supports("text-fit: scale-inline") || ("textFit" in document.documentElement.style)); },
      "css-random": function () { return CSS.supports("width: random(1px, 2px)"); },
      "speculation-rules": function () { return (typeof HTMLScriptElement !== "undefined" && HTMLScriptElement.supports && HTMLScriptElement.supports("speculationrules")); },
      // ── added in the 2026-07-26 refresh ──
      // No honest synchronous probe. img.sizes is an unvalidated reflected
      // DOMString, so setting "auto" and reading it back returns "auto" in
      // EVERY engine, supporting or not. Proving it properly means laying out
      // a lazy <img> in a narrow box with straddling width descriptors and
      // waiting on currentSrc, which is async and far too much machinery for a
      // status chip. Same honest-false convention as jpeg-xl below.
      "sizes-auto": function () { return (false); },
      "gap-decorations": function () { return CSS.supports("row-rule: 1px solid red") || CSS.supports("row-rule-style: solid"); },
      "border-shape": function () { return CSS.supports("border-shape: circle(50%)"); },
      "heading-pseudo": function () { return CSS.supports("selector(:heading)"); },
      "stretch-sizing": function () { return CSS.supports("width: stretch"); },
      // Firefox 153 answers @supports for ::-webkit-scrollbar even though it
      // only implements a subset, which is the whole point of the card: the
      // probe tells you the selector parses, never that the styling lands.
      "wk-scrollbar": function () { return CSS.supports("selector(::-webkit-scrollbar)"); },
      "reference-target": function () { return (typeof ShadowRoot !== "undefined" && "referenceTarget" in ShadowRoot.prototype); },
      "scoped-registries": function () {
        if (typeof CustomElementRegistry === "undefined") return false;
        try { return !!new CustomElementRegistry(); } catch (e) { return false; }
      },
      "wasm-jspi": function () { return (typeof WebAssembly !== "undefined" && typeof WebAssembly.Suspending === "function"); },
      // No synchronous probe exists for either of these, so they follow the
      // same honest-false convention as jpeg-xl and route-matching above: a
      // bad import-attribute type rejects the module load asynchronously, and
      // an ML-DSA key generation is a Promise. Better a chip that reads "no"
      // than a probe that pretends to know. The card text carries the status.
      "import-text": function () { return (false); },
      "pq-webcrypto": function () { return (false); },
      "cpu-performance": function () { return ("cpuPerformance" in navigator); },
      "container-timing": function () {
        return (typeof PerformanceObserver !== "undefined" &&
                Array.isArray(PerformanceObserver.supportedEntryTypes) &&
                PerformanceObserver.supportedEntryTypes.indexOf("container") !== -1);
      },
      // Support only. Whether entries ever ARRIVE also depends on the document
      // being visible, which no synchronous probe can answer for a future frame.
      "loaf": function () {
        return (typeof PerformanceObserver !== "undefined" &&
                Array.isArray(PerformanceObserver.supportedEntryTypes) &&
                PerformanceObserver.supportedEntryTypes.indexOf("long-animation-frame") !== -1);
      },

      // ── 2026-07-30 sweep ──
      "sanitizer": function () { return (typeof Element !== "undefined" && "setHTML" in Element.prototype); },
      "media-pseudo": function () { return CSS.supports("selector(:playing)"); },
      // Three separate methods, so the chip reports the weakest link rather
      // than the best case: a browser with two of the three has not shipped
      // "the trio", and a green chip there would be a lie of omission.
      "tc39-trio": function () {
        return (typeof Math.sumPrecise === "function" &&
                typeof Map.prototype.getOrInsert === "function" &&
                typeof Iterator !== "undefined" && typeof Iterator.concat === "function");
      },
      "crisp-edges": function () { return CSS.supports("image-rendering", "crisp-edges"); },
      "skip-ink-all": function () { return CSS.supports("text-decoration-skip-ink", "all"); },
      // focus() accepts any object without complaining, so the presence of the
      // OPTION cannot be probed from the call's result. WebIDL converts the
      // dictionary eagerly, reading every member it KNOWS about, so a getter
      // that fires is proof the UA has focusVisible in its FocusOptions. An
      // engine without the member never touches it. Works on a detached
      // element because conversion happens before any focusability check.
      "focus-visible-opt": function () {
        var seen = false;
        var el = document.createElement("button");
        try { el.focus({ get focusVisible() { seen = true; return false; } }); } catch (e) { return false; }
        return seen;
      },
      "margin-trim": function () { return CSS.supports("margin-trim", "block"); },
      "supports-at-rule": function () { return CSS.supports("at-rule(@container)"); },
      "window-drag": function () { return CSS.supports("window-drag", "move"); },
      "paint-time": function () {
        try {
          var e = performance.getEntriesByType("paint")[0];
          return !!(e && "paintTime" in e);
        } catch (err) { return false; }
      },
      "content-type-rt": function () {
        try {
          var e = performance.getEntriesByType("resource")[0];
          return !!(e && "contentType" in e);
        } catch (err) { return false; }
      },
      // Origin-trial only, and the entry type is not advertised in
      // supportedEntryTypes until the trial token is present, so this reads
      // false for essentially every visitor. That is the honest answer.
      "soft-nav": function () {
        return (typeof PerformanceObserver !== "undefined" &&
                Array.isArray(PerformanceObserver.supportedEntryTypes) &&
                PerformanceObserver.supportedEntryTypes.indexOf("soft-navigation") !== -1);
      },
      // No honest synchronous probe, and this one is a trap rather than a gap.
      // fetch() validates a method name only against its blocklist (CONNECT,
      // TRACE, TRACK), so constructing a QUERY Request and reading .method back
      // returns true in EVERY engine, supporting or not, exactly like the
      // sizes-auto probe above. The capability that matters is whether any
      // cache on the path stores the response, which a page cannot observe.
      "http-query": function () { return (false); },
      // No synchronous probe: the four measurement entries here are a response
      // header, a proposal, and two fields that only exist once a speculation
      // has run. Honest-false, same convention as jpeg-xl above.
      "spec-measure": function () { return (false); },
      // Interop 2027 batch (2026-10-08)
      // inherit() and ident() are arbitrary substitution functions: an engine that
      // implements one accepts it at parse time, so CSS.supports() is the real answer.
      "inherit-fn": function () { return CSS.supports("color: inherit(--x)"); },
      "ident-fn": function () { return CSS.supports('animation-name: ident("a" 1)'); },
      "baseline-source": function () { return CSS.supports("baseline-source: last"); },
      "filter-fn": function () { return CSS.supports("background-image: filter(linear-gradient(transparent, transparent), grayscale(1))"); },
      "counter-style": function () { return "CSSCounterStyleRule" in window; },
      "symbols-fn": function () { return CSS.supports('list-style-type: symbols(cyclic "*")'); },
      "snap-pair": function () { return CSS.supports("scroll-snap-type: pair") || CSS.supports("scroll-snap-type: pair mandatory"); },
      "polygon-round": function () { return CSS.supports("clip-path: polygon(round 20px, 0 0, 100% 0, 0 100%)"); },
      // Safari parses only -webkit-box-decoration-break, so the unprefixed form is the question.
      "box-decoration-break": function () { return CSS.supports("box-decoration-break: clone"); },
      "object-view-box": function () { return CSS.supports("object-view-box: inset(10%)"); },
      "line-clamp": function () { return CSS.supports("line-clamp: 3"); },
      "text-size-adjust": function () { return CSS.supports("text-size-adjust: none"); },
      "flex-wrap-balance": function () { return CSS.supports("flex-wrap: balance"); },
      // Batch B (Interop 2027). :host(:has()) parses only where it is implemented:
      // Chrome 152 returns false and its shadow-host match stays unmatched.
      "host-has": function () { return CSS.supports("selector(:host(:has(a)))"); },
      "anchored-cq": function () { return CSS.supports("container-type: anchored"); },
      "has-slotted": function () { return CSS.supports("selector(:has-slotted)"); },
      "pseudo-api": function () { return ("CSSPseudoElement" in window); },
      "link-params": function () { return CSS.supports("link-parameters: none"); },
      "snap-events": function () { return ("onscrollsnapchange" in window); },
      "frame-sizing": function () { return CSS.supports("frame-sizing: content-height"); },
      "viewport-segments": function () { return (!!window.viewport && "segments" in window.viewport); },
      "device-posture": function () { return ("devicePosture" in navigator); },
      // An engine with customized built-ins records the "is value" from
      // createElement's options and serializes it as an is="" attribute; one
      // without ignores the option. Detached element, nothing defined or attached.
      "is-builtins": function () { return document.createElement("button", { is: "x-probe" }).outerHTML.indexOf("is=") !== -1; },
      // An unsupported input type falls back to "text" when read back.
      "input-week": function () { var i = document.createElement("input"); i.type = "week"; return i.type === "week"; },
      // Constructing the stream is the test: an unknown format throws a TypeError.
      "brotli-stream": function () { return (new CompressionStream("brotli"), true); },
      "trusted-types": function () { return "trustedTypes" in window; },
      // Presence of the API. The constructor also needs Document-Policy: js-profiling,
      // which this page doesn't send, so it throws here even where this reads true.
      "js-profiler": function () { return "Profiler" in window; },
      "idle-callback": function () { return "requestIdleCallback" in window; },
      "bfcache-reasons": function () { return "PerformanceNavigationTiming" in window && "notRestoredReasons" in PerformanceNavigationTiming.prototype; },
      "layout-shift": function () { return "LayoutShift" in window; },
      "opaque-range": function () { return "OpaqueRange" in window && "createValueRange" in HTMLTextAreaElement.prototype; },
      // context-fill only, one of the bundle's four parts. WebKit's parser grammar
      // for fill omits the keyword (marked unimplemented), so this reads false there.
      "svg-targeted": function () { return CSS.supports("fill", "context-fill"); },
      // features() lists every policy-controlled feature the engine knows. Measured
      // 2026-10-08: false in Chromium 152, true in Chrome 155 and Canary 157.
      "iframe-media-pause": function () { return !!(document.featurePolicy && document.featurePolicy.features().indexOf("media-playback-while-not-visible") !== -1); },
      "contact-picker": function () { return "ContactsManager" in window; },
      "webvtt": function () { return "VTTCue" in window; },
      // A null handler registers nothing; an engine without the action throws a
      // TypeError converting the enum, which sup() turns into false.
      "media-toggles": function () { return "mediaSession" in navigator && (navigator.mediaSession.setActionHandler("togglecamera", null), true); },
      "aria-notify": function () { return "ariaNotify" in Element.prototype; },
      "webcodecs": function () { return "VideoEncoder" in window; },
      // Presence only. Never calls requestDevice(), so no picker opens.
      "webusb": function () { return "usb" in navigator; },
    };
  var state = {};
  Object.keys(checks).forEach(function (k) { state[k] = sup(checks[k]); });
  var rules = [];
  Object.keys(state).forEach(function (k) {
    if (state[k] === false) rules.push('.demo[data-cap="' + k + '"] .unsupported,.demo[data-cap="' + k + '"] .hic-fail{display:block}');
  });
  if (rules.length) {
    var s = document.createElement("style");
    s.textContent = rules.join("");
    document.head.appendChild(s);
  }
  return { sup: sup, checks: checks, state: state };
})();
