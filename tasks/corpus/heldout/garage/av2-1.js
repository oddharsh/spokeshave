
(function(){
  // The demo: report whether each image decoded. img.decode() rejects on a file
  // the browser fetched and could not read, which is the case this page is about.
  var out = document.getElementById("av2-verdict");
  var a = document.getElementById("av2-a"), b = document.getElementById("av2-b"), c = document.getElementById("av2-c");
  if (out && a && b && c && a.decode) {
    var ok = function(img){ return img.decode().then(function(){ return img.naturalWidth > 0; }, function(){ return false; }); };
    Promise.all([ok(a), ok(b), ok(c)]).then(function(r){
      var picked = c.currentSrc && c.currentSrc.indexOf("demo-av2") >= 0 ? "the AV2 source" : "the WebP fallback";
      var s = "AV1: <b>" + (r[0] ? "drew" : "broken") + "</b>. AV2: <b>" + (r[1] ? "drew" : "broken") + "</b>. With a fallback, your browser chose " + picked + ", which <b>" + (r[2] ? "drew" : "broke") + "</b>.";
      if (r[1]) s += " Your browser decodes AV2, which none did when this was written.";
      else if (!r[2] && picked === "the AV2 source") s += " That's the trap: the type matched, the decode failed, and the fallback never loaded.";
      else if (!r[0]) s += " This browser doesn't decode AVIF at all, so the fallback did its job.";
      out.innerHTML = s;
    });
  }
  // Press and hold: on while a pointer or Space/Enter is down on el, off on release.
  var hold = function(el, set){
    var on = function(e){ e.preventDefault(); set(true); }, off = function(){ set(false); };
    el.addEventListener("pointerdown", function(e){ if (e.button) return; el.setPointerCapture(e.pointerId); on(e); });
    ["pointerup", "pointercancel", "lostpointercapture", "blur"].forEach(function(t){ el.addEventListener(t, off); });
    el.addEventListener("keydown", function(e){ if ((e.key === " " || e.key === "Enter") && !e.repeat) on(e); });
    el.addEventListener("keyup", function(e){ if (e.key === " " || e.key === "Enter") off(); });
    el.addEventListener("click", function(e){ e.preventDefault(); });
  };

  // The figures: a click flips AV1 and AV2 in place, and the source sits behind
  // its own hold button, so a quick back and forth never passes through it.
  var figs = document.querySelectorAll(".av2-fig");
  for (var i = 0; i < figs.length; i++) (function(fig){
    var imgs = fig.querySelectorAll(".av2-stack img"), k = 1, held = false;
    if (imgs.length !== 3) return;
    var tag = document.createElement("p"); tag.className = "av2-tag";
    var btn = document.createElement("button"); btn.type = "button"; btn.className = "xp-button compact"; btn.textContent = "Hold to see the source";
    var show = function(){ var n = held ? 0 : k; for (var j = 0; j < 3; j++) imgs[j].className = j === n ? "on" : ""; tag.textContent = imgs[n].getAttribute("data-label") + (held ? "" : " (click to flip AV1 and AV2)"); };
    fig.classList.add("flip"); fig.insertBefore(tag, fig.firstChild); fig.querySelector(".av2-stack").after(btn); show();
    fig.querySelector(".av2-stack").addEventListener("click", function(){ k = 3 - k; show(); });
    hold(btn, function(on){ held = on; show(); });
    // A lazy image that is display:none is never near the viewport, so the two
    // hidden frames would never fetch and the first flip would show a blank.
    // Promote all three to eager once the figure itself comes close.
    var eager = function(){ for (var j = 0; j < 3; j++) imgs[j].loading = "eager"; };
    if ("IntersectionObserver" in window) {
      var io = new IntersectionObserver(function(es){ if (es[0].isIntersecting) { eager(); io.disconnect(); } }, { rootMargin: "400px" });
      io.observe(fig);
    } else eager();
  })(figs[i]);

  // Decoding here: on a click, start the AV2 worker (src/client/garage/av2-decode.ts),
  // decode the demo file and the first sample, and open the viewer. Each other
  // sample decodes the first time it's picked. Nothing is fetched before the
  // click, so a reader who skips it pays 0 bytes.
  var go = document.getElementById("av2-go"), run = document.getElementById("av2-run"), live = document.getElementById("av2-live");
  if (go && run && live) go.addEventListener("click", function(){
    if (typeof Worker === "undefined" || typeof WebAssembly === "undefined") { run.textContent = "This browser has no WebAssembly or no workers, so the decoder can't run here."; return; }
    go.disabled = true;
    run.textContent = "Fetching the decoder...";
    var worker = new Worker("/garage/av2-decode.js", { type: "module" }), waiting = {}, next = 0, queue = Promise.resolve();
    worker.onmessage = function(e){ var p = waiting[e.data.id]; delete waiting[e.data.id]; if (e.data.error) p.reject(new Error(e.data.error)); else p.resolve(e.data); };
    worker.onerror = function(){ run.textContent = "The decoder failed to start in this browser."; go.disabled = false; };
    // one at a time: the worker is one thread, and a queue reads clearer in the times
    var decode = function(url){
      var job = queue.then(function(){ return fetch(url); }).then(function(r){ if (!r.ok) throw new Error(url + ": HTTP " + r.status); return r.arrayBuffer(); }).then(function(buf){
        return new Promise(function(resolve, reject){ var id = next++; waiting[id] = { resolve: resolve, reject: reject }; worker.postMessage({ id: id, buf: buf }, [buf]); });
      }).then(function(d){ return { img: new ImageData(new Uint8ClampedArray(d.rgba), d.width, d.height), ms: Math.round(d.decodeMs) }; });
      queue = job.catch(function(){});
      return job;
    };
    var paint = function(canvas, img){ canvas.width = img.width; canvas.height = img.height; canvas.getContext("2d").putImageData(img, 0, 0); };

    // The viewer: AV1 and AV2 for one sample, flipped in one frame or side by
    // side in two that pan together. The source is a hold, never a flip state.
    var v = document.getElementById("av2v"), stage = v.querySelector(".av2v-stage"), cap = v.querySelector(".av2v-cap");
    var picks = v.querySelectorAll(".av2v-pick"), panes = v.querySelectorAll(".av2v-pane"), ports = v.querySelectorAll(".av2v-port");
    var st = { view: "flip", zoom: "1", flip: "av2", held: false, wantSrc: false, pick: null }, pending = {}, done = {};
    // one decode per sample, however often it is picked; a failure can retry
    var get = function(btn){
      var s = btn.getAttribute("data-stem");
      return pending[s] || (pending[s] = decode(url(btn, "av2")).then(function(d){ done[s] = d; return d; }, function(err){ delete pending[s]; throw err; }));
    };
    var each = function(list, fn){ Array.prototype.forEach.call(list, fn); };
    // Each sample by stem, to its shipped AVIF. The table lives here rather than
    // in the markup so every URL the viewer loads is built from a constant: a
    // button's stem only picks the entry (CodeQL js/xss-through-dom).
    var SAMPLES = { "XT507488": "XT507488.f028baef", "XT507525": "XT507525.c937a50e", "XT508319": "XT508319.bf0268a0", "XT507399": "XT507399.9b833151", "XT500084": "XT500084.59879478", "XT508194": "XT508194.c87cecd3", "XT500071": "XT500071.6c8d91b7", "XT509063": "XT509063.64ad953e", "L1000069_3": "L1000069_3.14982648", "L1009919_2": "L1009919_2.7cb5ea82", "L1009920": "L1009920.9257763c" };
    var url = function(btn, kind){
      var file = SAMPLES[btn.getAttribute("data-stem")], stem = file.split(".")[0];
      return kind === "av1" ? "/i/" + file + ".avif" : "/garage/av2/" + stem + (kind === "av2" ? "-av2.avif" : "-src.webp");
    };
    var press = function(sel, val){ each(v.querySelectorAll("button[" + sel + "]"), function(b){ b.setAttribute("aria-pressed", String(b.getAttribute(sel) === val)); }); };
    var render = function(){
      var p = st.pick, shows = st.held ? ["src", "src"] : st.view === "flip" ? [st.flip] : ["av1", "av2"];
      stage.setAttribute("data-view", st.view);
      each(panes, function(pane, i){
        if (!shows[i]) return;
        var s = shows[i], t = s === "src" ? "Source tile, lossless" : p.getAttribute("data-" + s);
        if (s === "av2" && !done[p.getAttribute("data-stem")]) t += ", decoding...";
        if (st.view === "flip" && !st.held) t += " (click or Space to flip)";
        pane.setAttribute("data-show", s);
        pane.querySelector(".av2v-label").textContent = t;
      });
    };
    // Keep the same point centred when the zoom or the frame width changes.
    var setZoom = function(z){
      var ref = ports[0], cx = (ref.scrollLeft + ref.clientWidth / 2) / ref.scrollWidth, cy = (ref.scrollTop + ref.clientHeight / 2) / ref.scrollHeight;
      st.zoom = z; press("data-zoom", z);
      each(v.querySelectorAll(".av2v-layer"), function(l){ l.style.width = z === "fit" ? "100%" : 600 * Number(z) + "px"; });
      each(ports, function(port){ port.scrollLeft = cx * port.scrollWidth - port.clientWidth / 2; port.scrollTop = cy * port.scrollHeight - port.clientHeight / 2; });
    };
    var select = function(btn){
      var stem = btn.getAttribute("data-stem");
      st.pick = btn; press("data-stem", stem);
      each(panes, function(pane){
        pane.querySelector(".av1").src = url(btn, "av1");
        pane.querySelector(".av1").alt = btn.getAttribute("data-alt");
      });
      cap.textContent = btn.getAttribute("data-cap");
      var drawn = function(d){ if (st.pick !== btn) return; each(v.querySelectorAll(".av2"), function(c){ paint(c, d.img); }); cap.textContent = btn.getAttribute("data-cap") + " This AV2 file decoded here in " + d.ms + " ms."; render(); };
      if (done[stem]) drawn(done[stem]);
      else {
        each(v.querySelectorAll(".av2"), function(c){ c.getContext("2d").clearRect(0, 0, c.width, c.height); });
        get(btn).then(drawn, function(err){ if (st.pick === btn) cap.textContent = "The decode failed: " + err.message; });
      }
      if (st.wantSrc) needSrc();
      render(); setZoom(st.zoom);
    };
    // The lossless source runs 109 to 599 KB a tile, so it is fetched only once
    // a reader reaches for it, and then for each sample picked after that.
    var needSrc = function(){
      st.wantSrc = true;
      each(panes, function(pane){
        var img = pane.querySelector(".src");
        if (!img) { img = document.createElement("img"); img.className = "src"; img.width = img.height = 600; img.decoding = "async"; pane.querySelector(".av2v-layer").appendChild(img); }
        if (img.getAttribute("src") !== url(st.pick, "src")) { img.src = url(st.pick, "src"); img.alt = st.pick.getAttribute("data-alt"); }
      });
    };
    each(picks, function(b){
      if (!Object.prototype.hasOwnProperty.call(SAMPLES, b.getAttribute("data-stem"))) { b.disabled = true; return; }
      b.addEventListener("click", function(){ select(b); });
    });
    each(v.querySelectorAll("button[data-view]"), function(b){ b.addEventListener("click", function(){
      st.view = b.getAttribute("data-view"); press("data-view", st.view); render(); setZoom(st.zoom);
    }); });
    each(v.querySelectorAll("button[data-zoom]"), function(b){ b.addEventListener("click", function(){ setZoom(b.getAttribute("data-zoom")); }); });
    var srcBtn = document.getElementById("av2v-src");
    hold(srcBtn, function(on){ if (on) needSrc(); st.held = on; render(); });
    srcBtn.addEventListener("pointerenter", needSrc); srcBtn.addEventListener("focus", needSrc);
    var flip = function(){ if (st.view === "flip" && !st.held) { st.flip = st.flip === "av1" ? "av2" : "av1"; render(); } };
    each(ports, function(port){
      // side by side: whichever frame scrolls, the other follows. Equal values
      // fire no scroll event, so the echo ends there.
      port.addEventListener("scroll", function(){ each(ports, function(o){ if (o !== port && o.offsetParent) { if (o.scrollLeft !== port.scrollLeft) o.scrollLeft = port.scrollLeft; if (o.scrollTop !== port.scrollTop) o.scrollTop = port.scrollTop; } }); });
      // a mouse drag pans (touch pans natively); a click that didn't move flips
      var drag = null;
      port.addEventListener("pointerdown", function(e){ if (e.pointerType === "mouse" && !e.button) { drag = { x: e.clientX, y: e.clientY, l: port.scrollLeft, t: port.scrollTop, moved: false }; port.setPointerCapture(e.pointerId); } });
      port.addEventListener("pointermove", function(e){
        if (!drag) return;
        var dx = e.clientX - drag.x, dy = e.clientY - drag.y;
        if (Math.abs(dx) + Math.abs(dy) > 4) drag.moved = true;
        if (drag.moved) { port.scrollLeft = drag.l - dx; port.scrollTop = drag.t - dy; }
      });
      port.addEventListener("pointerup", function(){ var moved = drag && drag.moved; drag = null; if (!moved) flip(); });
      port.addEventListener("pointercancel", function(){ drag = null; });
    });
    v.addEventListener("keydown", function(e){
      if (e.target.tagName === "BUTTON") return;
      if (e.key === " ") { e.preventDefault(); flip(); }
      else if ((e.key === "s" || e.key === "S") && !e.repeat) { needSrc(); st.held = true; render(); }
    });
    v.addEventListener("keyup", function(e){ if ((e.key === "s" || e.key === "S") && st.held) { st.held = false; render(); } });

    var t0 = performance.now();
    live.hidden = false;
    select(picks[0]);
    Promise.all([get(picks[0]), decode("/garage/av2/demo-av2.avif")]).then(function(r){
      paint(document.getElementById("av2-demo-canvas"), r[1].img);
      run.innerHTML = "Decoded 2 AV2 files on this device in <b>" + Math.round(performance.now() - t0) + " ms</b>, fetching and compiling the decoder included. The decodes alone took " + r[0].ms + " and " + r[1].ms + " ms.";
    }, function(err){ run.textContent = "The decode failed: " + err.message; go.disabled = false; });
  });
})();
