
/* loupe / magnifier: same cursor-following architecture as the site's tooltips:
   popover API for show/hide, pointer events for tracking, hover-gated, no rAF
   (the browser batches the custom-property-driven transform to its own cadence).
   the glass is centred ON the cursor and shows that exact spot of THIS card's
   encoded file (img.currentSrc, avif for avif cards, jpeg for jpeg) magnified
   with image-rendering:pixelated, so you can A/B the artifacts spot-for-spot. */
(function () {
  "use strict";
  if (matchMedia("(hover: none)").matches || matchMedia("(pointer: coarse)").matches) return;
  var loupe = document.getElementById("loupe");
  var glass = document.getElementById("loupe-glass");
  if (!loupe || !glass || typeof loupe.showPopover !== "function") return;  // needs popover support
  var Z = 3.2, L = 180, active = null;   // L must match the .glass width/height in CSS

  function load(img) {
    active = img;
    glass.style.backgroundImage = "url('" + img.currentSrc.replace(/'/g, "%27") + "')";
    glass.style.backgroundSize = (img.naturalWidth * Z) + "px " + (img.naturalHeight * Z) + "px";
  }
  function place(e) {
    // --lx/--ly = raw cursor; the CSS translate offsets so the glass centre lands here
    loupe.style.setProperty("--lx", e.clientX + "px");
    loupe.style.setProperty("--ly", e.clientY + "px");
    var r = active.getBoundingClientRect();
    var rx = (e.clientX - r.left) / r.width, ry = (e.clientY - r.top) / r.height;
    // centre the spot under the cursor in the L×L glass well
    glass.style.backgroundPosition =
      (L / 2 - rx * active.naturalWidth * Z) + "px " + (L / 2 - ry * active.naturalHeight * Z) + "px";
  }
  var root = document.querySelector(".content") || document.body;
  root.addEventListener("pointerover", function (e) {
    var img = e.target.closest && e.target.closest(".enc-card img");
    if (!img || img === active) return;
    if (!img.naturalWidth) { img.addEventListener("load", function () {}, { once: true }); return; }
    load(img); place(e);
    if (!loupe.matches(":popover-open")) loupe.showPopover();
  });
  root.addEventListener("pointermove", function (e) {
    if (active && loupe.matches(":popover-open")) place(e);
  }, { passive: true });
  root.addEventListener("pointerout", function (e) {
    var to = e.relatedTarget;
    if (to && to.closest && to.closest(".enc-card img")) return;  // moving onto another card
    if (loupe.matches(":popover-open")) loupe.hidePopover();
    active = null;
  });
})();
