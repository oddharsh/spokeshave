
// record at swap-out whether the browser attached a ViewTransition to this nav
addEventListener("pageswap", (e) => {
  try { sessionStorage.setItem("vt-min-swap", e.viewTransition ? "1" : "0"); } catch (_) {}
});

const el = document.getElementById("support");
const yn = (b) => b ? '<span class="y v">yes</span>' : '<span class="n v">NO</span>';
el.innerHTML =
  "cross-document VT rule support (CSSViewTransitionRule): " + yn("CSSViewTransitionRule" in window) + "<br>" +
  "same-document VT (document.startViewTransition): " + yn(!!document.startViewTransition) + "<br>" +
  "speculation rules (prerender): " + yn(!!(HTMLScriptElement.supports && HTMLScriptElement.supports("speculationrules"))) + "<br>" +
  "prefers-reduced-motion: " + (matchMedia("(prefers-reduced-motion: reduce)").matches ? '<span class="n v">reduce (transitions off!)</span>' : '<span class="y v">no-preference</span>') + "<br>" +
  "engine: <span class=v>" + (navigator.userAgent.match(/(Chrome|Version)\/[\d.]+/g) || []).join(" · ") + "</span>";

