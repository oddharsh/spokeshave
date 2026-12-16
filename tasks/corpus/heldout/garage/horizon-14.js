
// Live capability detection: fills the chip strip and flags each card/row
// as supported or not, in THIS visitor's browser. try/catch because
// CSS.supports() and IDL probes throw on some engines.
(function () {
  var sup = function (fn) { try { return !!fn(); } catch (e) { return false; } };
  var hintProbe = function () {
    var d = document.createElement("div");
    try { d.popover = "hint"; return d.popover === "hint"; } catch (e) { return false; }
  };
  // probes were hoisted into <head> so the fallback notes paint correctly the
  // first time (see the comment up there). Reuse them; base-select needs the DOM.
  var checks = Object.assign({}, (window.__horizonCaps && window.__horizonCaps.checks) || {}, {
    "base-select": function () { var el = document.querySelector('.bsel-field'); try { return !!(el && getComputedStyle(el).appearance === 'base-select'); } catch (e) { return false; } },
  });
  var label = {
    "text-box-trim": "text-box-trim",
    "contrast-color": "contrast-color()",
    "interestfor": "interestfor",
    "anchor-positioning": "anchor-pos",
    "scroll-driven": "scroll-anim",
    "popover-hint": "popover=hint",
    "field-sizing": "field-sizing",
    "view-transitions": "view-transition",
    "base-select": "base-select",
    "corner-shape": "corner-shape",
    "interpolate-size": "calc-size()",
    "scheduler-yield": "scheduler.yield",
    "html-in-canvas": "drawElementImage",
    "masonry": "masonry",
    "jpeg-xl": "jpeg-xl",
    "hdr-agtm": "HDR-AGTM",
    "route-matching": "route-match",
    "css-carousel": "CSS carousel",
    "invoker-commands": "command",
    "css-scope": "@scope",
    "custom-highlight": "::highlight()",
    "hidden-until-found": "until-found",
    "details-name": "details name",
    "relative-color": "oklch(from)",
    "at-property": "@property",
    "starting-style": "@starting-style",
    "light-dark": "light-dark()",
    "dsd": "decl shadow DOM",
    "model": "<model>",
    "close-watcher": "CloseWatcher",
    "switch-control": "<input switch>",
    "css-if": "if() · sibling-index()",
    "scroll-state": "scroll-state()",
    "reading-flow": "reading-flow",
    "doc-pip": "Document PiP",
    "temporal": "Temporal",
    "move-before": "moveBefore()",
    "cross-doc-vt": "cross-doc VT",
    "css-shape": "shape()",
    "text-wrap-pretty": "text-wrap:pretty",
    "css-function": "@function",
    "webtransport": "WebTransport",
    "sw-static-routing": "SW routing",
    "local-fonts": "local fonts",
    "webgpu": "WebGPU",
    "background-clip-border-area": "border-area",
    "text-fit": "text-fit",
    "css-random": "random()",
    "speculation-rules": "speculation",
    "sizes-auto": "sizes=auto",
    "gap-decorations": "gap decorations",
    "border-shape": "border-shape",
    "heading-pseudo": ":heading",
    "stretch-sizing": "width:stretch",
    "wk-scrollbar": "::-webkit-scrollbar",
    "reference-target": "referenceTarget",
    "scoped-registries": "scoped registries",
    "wasm-jspi": "Wasm JSPI",
    "import-text": "import type:text",
    "pq-webcrypto": "ML-DSA",
    "cpu-performance": "cpuPerformance",
    "container-timing": "container timing",
    "loaf": "LoAF",
    "accent-color": "AccentColor",
    "caret-shape": "caret-shape",
    "search-text": "::search-text",
    "revert-rule": "revert-rule",
    "attr-type": "attr(type())",
    "text-decoration-inset": "td-inset",
    "animation-trigger": "animation-trigger",
    "scroll-promise": "scroll promise",
    "xslt": "XSLTProcessor",
    "alpha-function": "alpha()",
    "color-mix-variadic": "color-mix(3+)",
    "font-width": "font-width",
    "overflow-anchor": "scroll anchoring",
    "typed-arithmetic": "typed calc()",
    "import-retry": "import() retry",
    "navigation-source": ":navigation-source",
    "http-query": "QUERY",
    "inherit-fn": "inherit()",
    "ident-fn": "ident()",
    "baseline-source": "baseline-source",
    "filter-fn": "filter() image",
    "counter-style": "@counter-style",
    "symbols-fn": "symbols()",
    "snap-pair": "snap-type: pair",
    "polygon-round": "polygon(round)",
    "box-decoration-break": "box-deco-break",
    "object-view-box": "object-view-box",
    "line-clamp": "line-clamp",
    "text-size-adjust": "text-size-adjust",
    "flex-wrap-balance": "flex-wrap:balance",
    "host-has": ":host(:has())",
    "anchored-cq": "anchored CQ",
    "has-slotted": ":has-slotted",
    "pseudo-api": "CSSPseudoElement",
    "link-params": "link-parameters",
    "snap-events": "scrollsnapchange",
    "frame-sizing": "frame-sizing",
    "viewport-segments": "viewport.segments",
    "device-posture": "devicePosture",
    "is-builtins": "is= built-ins",
    "input-week": "type=week",
    "brotli-stream": "brotli stream",
    "trusted-types": "Trusted Types",
    "js-profiler": "Profiler",
    "idle-callback": "idle callback",
    "bfcache-reasons": "notRestoredReasons",
    "layout-shift": "LayoutShift",
    "opaque-range": "OpaqueRange",
    "svg-targeted": "context-fill",
    "iframe-media-pause": "iframe media pause",
    "contact-picker": "Contact Picker",
    "webvtt": "VTTCue",
    "media-toggles": "togglecamera",
    "aria-notify": "ariaNotify()",
    "webcodecs": "WebCodecs",
    "webusb": "WebUSB",
  };
  var state = {};
  Object.keys(checks).forEach(function (k) { state[k] = sup(checks[k]); });

  // chip strip: each chip links to its card, and its title (which nav.js draws
  // as a Luna infotip) is the opening of that card's .note, minus the WebKit
  // position badge some notes start with. A sentence ends at punctuation
  // followed by anything but a lowercase letter, so "e.g. sticky" holds
  // together; sentences accrue until 60 characters, because a few cards open on
  // a teaser ("A second axis for border-radius.") that says little alone.
  var strip = document.getElementById("caps");
  var SENTENCE = /^.+?[.!?](?=\s+[^a-z]|$)/;
  var tipFor = function (card) {
    var note = card.querySelector(".note");
    if (!note) return "";
    note = note.cloneNode(true);
    note.querySelectorAll(".wk").forEach(function (b) { b.remove(); });
    var rest = note.textContent.replace(/\s+/g, " ").trim();
    var tip = "";
    while (rest && tip.length < 60) {
      var s = rest.match(SENTENCE);
      var piece = s ? s[0] : rest;
      tip = tip ? tip + " " + piece : piece;
      rest = rest.slice(piece.length).trim();
    }
    return tip;
  };
  Object.keys(label).forEach(function (k) {
    var card = document.querySelector('.demo[data-cap="' + k + '"]');
    var c = document.createElement("a");
    c.className = "chip " + (state[k] ? "yes" : "no");
    c.textContent = label[k];
    c.href = "#" + card.id;
    var tip = tipFor(card);
    if (tip) c.title = tip;
    strip.appendChild(c);
  });
  // The fragment jump lands on a card whose neighbours are still
  // content-visibility placeholders (360px). They render on the next frame at
  // their real heights, and a skipped subtree can't be a scroll anchor, so the
  // target slid up to 150px off the top (measured 2026-11-11, Chrome, #temporal).
  // Scrolling again once two frames have rendered lands it flush.
  strip.addEventListener("click", function (e) {
    var a = e.target.closest("a.chip");
    var t = a && document.getElementById(a.hash.slice(1));
    if (!t) return;
    requestAnimationFrame(function () {
      requestAnimationFrame(function () { t.scrollIntoView(); });
    });
  });

  // flag unsupported cards so their fallback note shows
  document.querySelectorAll(".demo[data-cap]").forEach(function (el) {
    var k = el.getAttribute("data-cap");
    if (k && state[k] === false) el.classList.add("no-support");
  });
  // dim watch-list rows whose feature is unsupported here
  document.querySelectorAll("#watch li[data-cap]").forEach(function (el) {
    var k = el.getAttribute("data-cap");
    var n = el.querySelector(".name");
    if (n) n.style.opacity = state[k] ? "1" : "0.55";
  });

  // NOTE: the "shipped" fill + ✓ tag used to be injected here from a hand-kept
  // list. That list never depended on feature detection, and injecting a <p> into
  // 12 cards after paint grew each one and shoved the page down (CLS 0.26 on
  // mobile). Both now ship as static markup on the sections themselves.
})();
