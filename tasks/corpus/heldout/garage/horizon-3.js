
      (function () {
        var card = document.querySelector('[data-cap="scheduler-yield"]');
        var dot = document.getElementById('sy-dot'),
            out = document.getElementById('sy-out'),
            fc  = document.getElementById('sy-frames'),
            rail = card && card.querySelector('.sy-rail'),
            bBtn = document.getElementById('sy-block'),
            yBtn = document.getElementById('sy-yield');
        if (!card || !dot || !bBtn || !yBtn) return;
        var raf = 0, frames = 0, last = 0, longest = 0, x = 0, dir = 1;
        function loop(now) {
          if (last) { var g = now - last; if (g > longest) longest = g; }
          last = now; frames++; if (fc) fc.textContent = frames;
          var w = (rail.clientWidth || 260) - 13;
          x += dir * 4; if (x >= w) { x = w; dir = -1; } if (x <= 0) { x = 0; dir = 1; }
          dot.style.transform = 'translateX(' + x + 'px)';
          raf = requestAnimationFrame(loop);
        }
        // only animate while the card is on screen, no idle main-thread cost.
        if ('IntersectionObserver' in window) {
          new IntersectionObserver(function (es) {
            es.forEach(function (e) {
              if (e.isIntersecting && !raf) { last = 0; raf = requestAnimationFrame(loop); }
              else if (!e.isIntersecting && raf) { cancelAnimationFrame(raf); raf = 0; }
            });
          }).observe(card);
        } else { raf = requestAnimationFrame(loop); }

        var hasYield = !!(window.scheduler && scheduler.yield);
        var yieldNow = hasYield ? function () { return scheduler.yield(); }
                                : function () { return new Promise(function (r) { setTimeout(r, 0); }); };
        function busy(ms) { var e = performance.now() + ms; while (performance.now() < e) {} }
        function tag(n) { var c = n > 100 ? 'hi' : 'lo'; return '<span class="' + c + '">' + Math.round(n) + 'ms</span>'; }
        function done(label, t) {
          var dur = Math.round(performance.now() - t);
          out.innerHTML = label + ': ' + dur + 'ms total, longest unbroken block ' + tag(longest) +
            (longest > 100 ? ' (the dot froze)' : ' (the dot kept gliding)');
          bBtn.disabled = yBtn.disabled = false;
        }
        function afterPaint(cb) {
          // wait one painted frame so the post-work gap is recorded, but never
          // hang if rAF is paused (hidden tab / headless). setTimeout backstop.
          var fired = false, go = function () { if (!fired) { fired = true; cb(); } };
          requestAnimationFrame(function () { requestAnimationFrame(go); });
          setTimeout(go, 150);
        }
        function run(label, fn) {
          bBtn.disabled = yBtn.disabled = true; longest = 0;
          var t = performance.now();
          Promise.resolve().then(fn).then(function () { afterPaint(function () { done(label, t); }); });
        }
        bBtn.onclick = function () { run('one synchronous task', function () { busy(600); }); };
        yBtn.onclick = function () { run('chunked + ' + (hasYield ? 'scheduler.yield()' : 'setTimeout fallback'),
          async function () { for (var i = 0; i < 30; i++) { busy(20); await yieldNow(); } }); };
      })();
      