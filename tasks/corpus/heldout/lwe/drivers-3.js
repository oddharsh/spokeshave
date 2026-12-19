
// ── Demo: diaphragm motion, point drive vs distributed drive ──────────
// Honest physical model: a dynamic cone is driven at its center, so a bending
// wave propagates outward with a phase lag proportional to frequency; at high
// frequency the rim lags the center and the surface breaks up. A planar membrane
// is driven evenly across its area, so every point moves in phase (pistonic).
(function(){
  var c = document.getElementById('drvCanvas'); if (!c) return;
  var ctx = c.getContext('2d'), fr = document.getElementById('drvFreq'), frL = document.getElementById('drvFreqL');
  var W = 560, H = 240, N = 120, amp = 24, t = 0;
  // Retina-crisp: the backing store is W*H logical px scaled by devicePixelRatio,
  // and the context is scaled so all drawing below stays in the 560x240 logical
  // space. Without this the 560px bitmap gets upscaled by CSS and reads soft.
  var dpr = 1;
  function fitDPR() {
    var d = Math.min(window.devicePixelRatio || 1, 2);
    if (d === dpr && c.width === W * d) return;
    dpr = d; c.width = W * dpr; c.height = H * dpr;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }
  fitDPR();
  var reduce = (window.matchMedia && matchMedia('(prefers-reduced-motion:reduce)').matches);
  function panel(cy, dynamic, f) {
    ctx.strokeStyle = '#ece0e6'; ctx.lineWidth = 1; ctx.beginPath(); ctx.moveTo(18, cy); ctx.lineTo(W - 18, cy); ctx.stroke();
    ctx.strokeStyle = dynamic ? '#7d8794' : '#a23b6c'; ctx.lineWidth = 2.3; ctx.beginPath();
    for (var i = 0; i <= N; i++) {
      var x = i / N, xp = 18 + (W - 36) * x, d = Math.abs(x - 0.5) * 2;
      var disp = dynamic ? Math.sin(t - f * d) * amp * (1 - 0.18 * d) : Math.sin(t) * amp;
      var y = cy - disp;
      i ? ctx.lineTo(xp, y) : ctx.moveTo(xp, y);
    }
    ctx.stroke();
    // drive indicator: a single coil at center (dynamic) vs evenly spaced points (planar)
    var ctr = cy - Math.sin(t) * amp;
    if (dynamic) { ctx.fillStyle = '#5a6470'; ctx.fillRect(W / 2 - 3, ctr - 5, 6, 10); }
    else { ctx.fillStyle = '#a23b6c'; for (var k = 0; k < 9; k++) { var xx = 18 + (W - 36) * (k + 0.5) / 9; ctx.fillRect(xx - 2, ctr - 4, 4, 8); } }
  }
  function draw() {
    var f = +fr.value;
    if (frL) frL.textContent = (f < 1 ? 'low' : f < 4 ? 'mid' : 'high') + ' (lag ' + (f).toFixed(1) + ' rad at the rim)';
    ctx.clearRect(0, 0, W, H);
    ctx.fillStyle = '#66707d'; ctx.font = '10px monospace';
    ctx.fillText('dynamic cone (driven at the coil)', 18, 14);
    ctx.fillText('planar membrane (driven everywhere)', 18, H / 2 + 12);
    panel(H * 0.30, true, f);
    panel(H * 0.80, false, f);
  }
  fr.addEventListener('input', draw);
  window.addEventListener('resize', function () { fitDPR(); draw(); });
  var running = false, raf = 0, last = 0; function loop(now) { if (!running) return; t += last ? Math.min(now - last, 50) * 0.0048 : 0.08; last = now || 0; draw(); raf = requestAnimationFrame(loop); }
  if (reduce) { t = 1.2; draw(); } else if ('IntersectionObserver' in window) { new IntersectionObserver(function (es) { es.forEach(function (e) { if (e.isIntersecting) { if (!running) { running = true; last = 0; loop(); } } else { running = false; if (raf) cancelAnimationFrame(raf); } }); }, { threshold: 0.1 }).observe(c); } else { running = true; loop(); }
})();
