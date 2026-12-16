
// pause the @property gradient spin (uncompositable, repaints every frame)
// unless its card is on-screen. reduced-motion users already get animation:none.
(function () {
  var el = document.querySelector(".prop-demo");
  if (!el) return;
  if (!("IntersectionObserver" in window)) { el.classList.add("in-view"); return; }
  new IntersectionObserver(function (entries) {
    entries.forEach(function (e) { el.classList.toggle("in-view", e.isIntersecting); });
  }, { rootMargin: "100px" }).observe(el);
})();
