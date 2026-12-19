
// ── Field Core Web Vitals (src/worker/vitals.ts) ──
(() => {
  const types = (window.PerformanceObserver && PerformanceObserver.supportedEntryTypes) || [];
  if (!navigator.sendBeacon || !types.length) return;
  const nav = performance.getEntriesByType("navigation")[0];
  const activation = (nav && nav.activationStart) || 0;
  const seen = (performance.getEntriesByType && performance.getEntriesByType("visibility-state")) || [];
  const bg = document.prerendering || activation > 0 ? false : seen.length ? seen[0].name === "hidden" : document.visibilityState === "hidden";
  const v = { p: location.pathname };
  const watch = (type, each, extra) => {
    if (!types.includes(type)) return false;
    try { new PerformanceObserver((l) => l.getEntries().forEach(each)).observe({ type, buffered: true, ...extra }); return true; }
    catch { return false; }
  };
  watch("largest-contentful-paint", (e) => { if (!bg) v.lcp = Math.max(0, e.startTime - activation); });
  let win = 0, first = 0, last = 0;
  if (watch("layout-shift", (e) => {
    if (e.hadRecentInput) return;
    if (e.startTime - last > 1000 || e.startTime - first > 5000) { win = 0; first = e.startTime; }
    win += e.value; last = e.startTime; v.cls = Math.max(v.cls, win);
  })) v.cls = 0;
  const interaction = (e) => { if (e.interactionId) v.inp = Math.max(v.inp || 0, e.duration); };
  watch("event", interaction, { durationThreshold: 40 });
  watch("first-input", interaction);
  let sent = false, later = null, abort = null;
  addEventListener("visibilitychange", () => {
    if (document.visibilityState !== "hidden") return;
    if (typeof fetchLater === "function" && !sent) {
      if (later && later.activated) return;
      if (abort) abort.abort();
      abort = new AbortController();
      try { later = fetchLater("/ledger/vitals", { method: "POST", body: JSON.stringify(v), signal: abort.signal }); return; } catch {}
    }
    if (sent) return;
    sent = true;
    try { navigator.sendBeacon("/ledger/vitals", JSON.stringify(v)); } catch {}
  });
})();
