
(() => {
  const D = document;
  const $ = (id) => D.getElementById(id);
  const on = (id, fn) => { const el = $(id); if (el) el.addEventListener("click", fn); };
  const say = (el, text) => { if (el) el.textContent = text; };
  const wire = (id, fn) => {
    const out = $(id + "-out");
    if (!out) return;
    on(id + "-go", () => {
      try { fn(out); } catch (e) { out.textContent = "Threw: " + (e && e.name ? e.name + ": " + e.message : String(e)); }
    });
  };
  const ms = (t0) => (performance.now() - t0).toFixed(1) + "ms";
  const num = (n) => Number(n).toLocaleString("en-US");
  const fixed = (n) => (typeof n === "number" ? n.toFixed(1) : String(n));

  // ── View Transitions ──
  {
    const panel = $("vt-panel");
    const states = [
      ["a", "My&nbsp;Documents", "folder view, click toggle to swap"],
      ["b", "Recycle&nbsp;Bin", "empty, same panel, morphed in"],
    ];
    let i = 0;
    const render = () => {
      i ^= 1;
      const [cls, title, sub] = states[i];
      panel.className = "vt-panel " + cls;
      panel.innerHTML = `<span class="trz">${title}<span class="sub">${sub}</span></span>`;
    };
    if (panel) on("vt-toggle", () => (typeof D.startViewTransition === "function" ? D.startViewTransition(render) : render()));
  }

  // ── scheduler.yield() ──
  {
    const card = D.querySelector('[data-cap="scheduler-yield"]');
    const dot = $("sy-dot"), out = $("sy-out"), fc = $("sy-frames"), rail = card && card.querySelector(".xhi");
    const bBtn = $("sy-block"), yBtn = $("sy-yield");
    if (card && dot && bBtn && yBtn) {
      let raf = 0, frames = 0, last = 0, longest = 0, x = 0, dir = 1;
      const loop = (now) => {
        if (last) longest = Math.max(longest, now - last);
        last = now;
        if (fc) fc.textContent = ++frames;
        const w = (rail.clientWidth || 260) - 13;
        x += dir * 4;
        if (x >= w) { x = w; dir = -1; }
        if (x <= 0) { x = 0; dir = 1; }
        dot.style.transform = `translateX(${x}px)`;
        raf = requestAnimationFrame(loop);
      };
      if ("IntersectionObserver" in window) {
        new IntersectionObserver((es) => {
          for (const e of es) {
            if (e.isIntersecting && !raf) { last = 0; raf = requestAnimationFrame(loop); }
            else if (!e.isIntersecting && raf) { cancelAnimationFrame(raf); raf = 0; }
          }
        }).observe(card);
      } else raf = requestAnimationFrame(loop);
      const hasYield = !!(window.scheduler && scheduler.yield);
      const yieldNow = () => (hasYield ? scheduler.yield() : new Promise((r) => setTimeout(r, 0)));
      const busy = (d) => { const e = performance.now() + d; while (performance.now() < e) {} };
      const afterPaint = (cb) => {
        let fired = false;
        const go = () => { if (!fired) { fired = true; cb(); } };
        requestAnimationFrame(() => requestAnimationFrame(go));
        setTimeout(go, 150);
      };
      const run = (label, fn) => {
        bBtn.disabled = yBtn.disabled = true;
        longest = 0;
        const t = performance.now();
        Promise.resolve().then(fn).then(() => afterPaint(() => {
          out.innerHTML = `${label}: ${Math.round(performance.now() - t)}ms total, longest unbroken block <span class="${longest > 100 ? "hi" : "lo"}">${Math.round(longest)}ms</span>${longest > 100 ? " (the dot froze)" : " (the dot kept gliding)"}`;
          bBtn.disabled = yBtn.disabled = false;
        }));
      };
      bBtn.onclick = () => run("one synchronous task", () => busy(600));
      yBtn.onclick = () => run("chunked + " + (hasYield ? "scheduler.yield()" : "setTimeout fallback"), async () => { for (let i = 0; i < 30; i++) { busy(20); await yieldNow(); } });
    }
  }

  // ── HTML-in-Canvas ──
  {
    const c = $("hic-canvas"), el = $("hic-source"), ctx = c && c.getContext && c.getContext("2d");
    if (ctx) {
      const draw = typeof ctx.drawElementImage === "function", LW = 320, LH = 120;
      const render = () => {
        const scale = ((c.clientWidth || LW) / LW) * Math.min(devicePixelRatio || 1, 2);
        const w = Math.round(LW * scale), h = Math.round(LH * scale);
        if (c.width !== w || c.height !== h) { c.width = w; c.height = h; }
        ctx.setTransform(scale, 0, 0, scale, 0, 0);
        if (draw && el) {
          try {
            ctx.clearRect(0, 0, LW, LH);
            ctx.save();
            ctx.translate(20, 14);
            ctx.transform(1, 0.06, -0.1, 1, 0, 0);
            ctx.drawElementImage(el, 0, 0);
            ctx.restore();
            return;
          } catch { ctx.restore(); }
        }
        ctx.fillStyle = "#f3f4f8"; ctx.fillRect(0, 0, LW, LH);
        ctx.fillStyle = "#7a808c"; ctx.textAlign = "center"; ctx.font = "11px Tahoma, sans-serif";
        ctx.fillText("ctx.drawElementImage() unavailable", LW / 2, LH / 2 - 6);
        ctx.fillText("Try a browser that supports it", LW / 2, LH / 2 + 12);
      };
      c.addEventListener("paint", render);
      render();
      addEventListener("resize", render);
    }
  }

  // ── Enhanced TextMetrics ──
  {
    const c = $("metrics-canvas"), out = $("metrics-output"), ctx = c && c.getContext("2d");
    if (c && out) {
      if (!ctx) out.textContent = "Canvas is unavailable here.";
      else {
        ctx.font = "24px Tahoma, sans-serif";
        ctx.fillText("My Documents", 20, 38);
        const metrics = ctx.measureText("My Documents");
        if (typeof metrics.getIndexFromOffset !== "function") out.textContent = "Enhanced TextMetrics is unavailable in this browser.";
        else {
          out.textContent = "Click the text to inspect its offset.";
          c.addEventListener("click", (ev) => {
            const rect = c.getBoundingClientRect();
            out.textContent = `Text offset: ${metrics.getIndexFromOffset(((ev.clientX - rect.left) * c.width) / rect.width - 20)} (UTF-16 code units).`;
          });
        }
      }
    }
  }

  // ── Custom Highlight API ──
  try {
    const p = $("hl-text");
    if ("highlights" in CSS && typeof Highlight !== "undefined" && p) {
      const node = p.firstChild, text = node.textContent;
      const ranges = ["resto-mod", "retaining its soul"].flatMap((ph) => {
        const i = text.indexOf(ph);
        if (i < 0) return [];
        const r = D.createRange();
        r.setStart(node, i);
        r.setEnd(node, i + ph.length);
        return [r];
      });
      if (ranges.length) CSS.highlights.set("frontier", new Highlight(...ranges));
    }
  } catch {}

  // ── cpuPerformance ──
  {
    const out = $("cpu-out");
    if (out) {
      if (!("cpuPerformance" in navigator)) out.textContent = "navigator.cpuPerformance is not available in this browser.";
      else {
        const t = navigator.cpuPerformance;
        const names = ["unknown (the browser declined to classify)", "1 · low", "2 · mid", "3 · high", "4 · fastest"];
        out.textContent = `navigator.cpuPerformance = ${t}  →  ${names[t] || "unrecognised tier"}`;
      }
    }
  }

  // ── moveBefore + Local Fonts ──
  {
    const frame = $("mb-frame"), a = $("mb-a"), b = $("mb-b");
    if (frame && a && b) {
      a.appendChild(frame);
      let inTray = a;
      on("mb-go", () => {
        const dest = inTray === a ? b : a;
        if (typeof dest.moveBefore === "function") { try { dest.moveBefore(frame, null); } catch { dest.appendChild(frame); } }
        else dest.appendChild(frame);
        inTray = dest;
      });
    }
    const lf = $("lf-go"), lfout = $("lf-out");
    if (lf && lfout) lf.addEventListener("click", async () => {
      if (!("queryLocalFonts" in window)) { lfout.textContent = "queryLocalFonts() isn't available in this browser (Chrome desktop only)."; return; }
      lf.disabled = true; lfout.textContent = "asking the OS…";
      try {
        const fonts = await window.queryLocalFonts();
        const fams = new Set(fonts.map((f) => f.family));
        const have = ["Verdana", "Tahoma", "Trebuchet MS", "Courier New"].filter((n) => fams.has(n));
        lfout.textContent = `${fonts.length} local fonts · the site's stacks present: ${have.join(", ") || "none"}`;
      } catch (e) { lfout.textContent = "blocked or denied: " + ((e && e.message) || e); }
      finally { lf.disabled = false; }
    });
  }

  // ── CloseWatcher + Document PiP + Temporal ──
  {
    const cwPanel = $("cw-panel"), hasCW = "CloseWatcher" in window;
    let cwWatcher = null;
    const cwHide = () => {
      if (!cwPanel) return;
      cwPanel.hidden = true;
      if (cwWatcher) { try { cwWatcher.destroy(); } catch {} cwWatcher = null; }
    };
    on("cw-open", () => {
      if (!cwPanel) return;
      cwPanel.hidden = false;
      if (hasCW) { try { cwWatcher = new CloseWatcher(); cwWatcher.onclose = cwHide; } catch {} }
    });
    on("cw-close", cwHide);
    if (!hasCW) D.addEventListener("keydown", (e) => { if (e.key === "Escape" && cwPanel && !cwPanel.hidden) cwHide(); });

    const pipBtn = $("pip-btn"), pipContent = $("pip-content");
    if (pipBtn && pipContent) {
      if (!("documentPictureInPicture" in window)) { pipBtn.disabled = true; pipBtn.textContent = "Document PiP unsupported"; }
      else {
        const pipLabel = pipBtn.textContent;
        pipBtn.addEventListener("click", () => {
          pipBtn.textContent = "Opening the window";
          documentPictureInPicture.requestWindow({ width: 320, height: 170 }).then((pip) => {
            pipBtn.textContent = "Popped out: close it to bring it home";
            for (const ss of D.styleSheets) {
              try {
                const st = pip.document.createElement("style");
                st.textContent = [...ss.cssRules].map((r) => r.cssText).join("");
                pip.document.head.appendChild(st);
              } catch {}
            }
            const holder = D.createComment("pip-placeholder");
            pipContent.replaceWith(holder);
            pip.document.body.style.margin = "10px";
            pip.document.body.appendChild(pipContent);
            pip.addEventListener("pagehide", () => { holder.replaceWith(pipContent); pipBtn.textContent = pipLabel; });
          }).catch((e) => { pipBtn.textContent = `The browser refused the window (${e.name})`; });
        });
      }
    }

    const tmp = $("tmp-out");
    if (tmp) {
      if (typeof Temporal === "undefined") tmp.textContent = "Temporal isn't available in this browser yet.";
      else try { const z = Temporal.Now.zonedDateTimeISO(); tmp.textContent = `${z}\n${z.timeZoneId} · ${z.calendarId}`; } catch (e) { tmp.textContent = "Temporal present but threw: " + e; }
    }
  }

  // ── 2026-07-30 + 2026-08-10 sweep demos ──
  {
    const inert = D.implementation.createHTMLDocument("");
    const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
    on("san-go", () => {
      const src = $("san-in").value, a = inert.createElement("div"), b = inert.createElement("div");
      try { a.setHTMLUnsafe(src); } catch { a.innerHTML = src; }
      const hasSan = typeof b.setHTML === "function";
      if (hasSan) b.setHTML(src); else b.textContent = src;
      $("san-unsafe").textContent = a.innerHTML || "(empty)";
      $("san-safe").textContent = hasSan ? (b.innerHTML || "(everything was stripped)") : "no setHTML() here, so this pane just escaped the input:\n" + esc(src);
    });

    on("tc39-go", () => {
      const lines = [], naive = [1e20, 0.1, -1e20].reduce((a, b) => a + b, 0);
      if (typeof Math.sumPrecise === "function") {
        lines.push("Math.sumPrecise([1e20, 0.1, -1e20]) -> " + Math.sumPrecise([1e20, 0.1, -1e20]), "  naive + reduce gives      -> " + naive + "   (the 0.1 fell off the end)");
      } else lines.push("Math.sumPrecise: not in this browser (naive sum gives " + naive + ")");
      if (typeof Map.prototype.getOrInsert === "function") {
        const m = new Map([["photos", 158]]);
        lines.push("", "getOrInsert('photos', 0)  -> " + m.getOrInsert("photos", 0) + "   (kept the existing value)", "getOrInsert('tracks', 0)  -> " + m.getOrInsert("tracks", 0) + "     (inserted the default)");
      } else lines.push("", "Map.prototype.getOrInsert: not in this browser");
      if (typeof Iterator !== "undefined" && typeof Iterator.concat === "function") {
        lines.push("", "[...Iterator.concat([1,2], [3,4])] -> [" + Array.from(Iterator.concat([1, 2], [3, 4])).join(", ") + "]");
      } else lines.push("", "Iterator.concat: not in this browser");
      $("tc39-out").textContent = lines.join("\n");
    });

    on("using-go", () => {
      if (typeof DisposableStack !== "function") { $("using-out").textContent = "DisposableStack: not in this browser"; return; }
      const lines = [], stack = new DisposableStack();
      stack.defer(() => lines.push("disposed: CDP session   (opened 1st, closed 2nd)"));
      stack.defer(() => lines.push("disposed: WebSocket     (opened 2nd, closed 1st)"));
      lines.push("render ran", "");
      stack.dispose();
      lines.push("", "stack.disposed -> " + stack.disposed);
      $("using-out").textContent = lines.join("\n");
    });

    on("iter-go", () => {
      const lines = [], has = (m) => typeof Iterator !== "undefined" && (m in Iterator || m in Iterator.prototype);
      if (has("zip")) lines.push("Iterator.zip([['a','b','c'], [1,2,3]]) -> " + Array.from(Iterator.zip([["a", "b", "c"], [1, 2, 3]]), (p) => p.join("")).join(" "));
      else lines.push("Iterator.zip: not in this browser");
      if (has("includes")) lines.push("[1,2,3].values().includes(2) -> " + [1, 2, 3].values().includes(2));
      else lines.push("Iterator.prototype.includes: not in this browser");
      if (has("join")) lines.push("['XP','Luna','Blue'].values().join(' / ') -> " + ["XP", "Luna", "Blue"].values().join(" / "));
      else lines.push("Iterator.prototype.join: not in this browser");
      if (has("chunks") && has("windows")) {
        const show = (it) => Array.from(it, (c) => "[" + c.join(",") + "]").join(" ");
        lines.push("[1..5].values().chunks(2)  -> " + show([1, 2, 3, 4, 5].values().chunks(2)), "[1..5].values().windows(2) -> " + show([1, 2, 3, 4, 5].values().windows(2)));
      } else lines.push("chunks/windows: not in this browser");
      $("iter-out").textContent = lines.join("\n");
    });

    const sarOut = $("sar-out");
    if (sarOut) {
      const probes = [
        ["at-rule(@container)", () => CSS.supports("at-rule(@container)")],
        ["at-rule(@scope)", () => CSS.supports("at-rule(@scope)")],
        ["at-rule(@function)", () => CSS.supports("at-rule(@function)")],
        ["selector(:has(a))  [old style]", () => CSS.supports("selector(:has(a))")],
        ["(display: grid)    [old style]", () => CSS.supports("display", "grid")],
      ];
      sarOut.textContent = probes.map(([lbl, fn]) => { let v; try { v = fn() ? "yes" : "no"; } catch { v = "threw"; } return `${lbl}  ->  ${v}`; }).join("\n") + "\n\nThe last two work everywhere; the at-rule() ones\nreturn no in engines that can't parse the function.";
    }

    const fvTgt = $("fv-target");
    if (fvTgt) {
      on("fv-on", () => fvTgt.focus({ focusVisible: true }));
      on("fv-off", () => fvTgt.focus({ focusVisible: false }));
    }

    on("pt-go", () => {
      const out = [], paints = performance.getEntriesByType("paint");
      if (!paints.length) {
        out.push(D.visibilityState !== "visible"
          ? `No paint entries yet, because this document isn't visible\n(visibilityState: ${D.visibilityState}). Browsers defer paint until it is,\nso this is the tab, not the feature. Foreground it and press again.`
          : "No paint entries, and this document IS visible, so this browser\nlikely doesn't implement paint timing at all.");
      }
      for (const e of paints) {
        let row = `${e.name}: startTime=${e.startTime.toFixed(1)}ms`;
        if ("paintTime" in e) row += `  paintTime=${Number(e.paintTime).toFixed(1)}ms`;
        else row += "   (no paintTime field here)";
        if ("presentationTime" in e && e.presentationTime != null) row += `  presentationTime=${Number(e.presentationTime).toFixed(1)}ms`;
        out.push(row);
      }
      $("pt-out").textContent = out.join("\n");
    });

    on("ct-go", () => {
      const rs = performance.getEntriesByType("resource");
      if (!rs.length) { $("ct-out").textContent = "No resource entries."; return; }
      const hasCT = "contentType" in rs[0], groups = {};
      for (const r of rs) { const k = hasCT ? (r.contentType || "(none reported)") : (r.initiatorType || "(unknown)"); groups[k] = (groups[k] || 0) + 1; }
      const head = hasCT ? `Grouped by contentType (${rs.length} resources):` : `No contentType field here, so this falls back to\ninitiatorType (${rs.length} resources):`;
      $("ct-out").textContent = head + "\n\n" + Object.keys(groups).sort().map((k) => `  ${k}  ×${groups[k]}`).join("\n");
    });

    const at = $("s8-at-out");
    if (at) {
      const sup = (a, b) => { try { return b !== undefined ? CSS.supports(a, b) : CSS.supports(a); } catch { return false; } };
      const vals = ["none", "view()", "view() alternate", "scroll()", "once", "repeat"].map((v) => `  animation-trigger: ${v}${" ".repeat(Math.max(1, 19 - v.length))}${sup("animation-trigger", v) ? "accepted" : "rejected"}`);
      const longhands = ["animation-trigger-behavior: alternate", "animation-trigger-timeline: view()"].map((d) => `  ${d}   ${sup(d) ? "accepted" : "rejected"}`);
      at.textContent = ["CSS.supports() in this browser:", "", ...vals, "", ...longhands].join("\n");
    }

    wire("s8-sp", (out) => {
      let ret;
      try { ret = D.createElement("div").scrollIntoView({ behavior: "smooth", block: "nearest" }); } catch (e) { ret = e; }
      const isPromise = ret && typeof ret.then === "function";
      const lines = ["el.scrollIntoView({behavior:'smooth'}) returned:", "  " + (isPromise ? "a Promise  (Chrome 150+)" : String(ret) + "   (the legacy void return)"), ""];
      if (isPromise) lines.push("so the call site is one line:", "  await el.scrollIntoView({behavior:'smooth'}); el.focus();");
      else lines.push("so the call site is still the scrollend dance:", "  el.scrollIntoView({behavior:'smooth'});", "  var t = setTimeout(done, 600);            // because scrollend", "  addEventListener('scrollend', function () {  // never fires when", "    clearTimeout(t); done();                   // already in view", "  }, {once: true});");
      out.textContent = lines.join("\n");
    });
  }

  // ── Interop 2027 Batch A / B / C / D demos ──
  wire("ia-sa", (out) => {
    const cs = getComputedStyle($("ia-sa-probe")), x = cs.overflowX, y = cs.overflowY;
    const verdict = y === "clip" ? "clip stays clip: this browser builds a single-axis scroll container." : y === "hidden" ? "clip became hidden: the legacy rule, so the box scrolls in both axes." : "an unexpected value, so this check can't say.";
    out.textContent = `overflow-x: ${x}, overflow-y: ${y}. ${verdict}`;
  });

  wire("ib-cn", (out) => {
    out.textContent = `row 1, yours: ${getComputedStyle($("ib-cn-a")).backgroundColor}\nrow 1, spec:  oklch(0.6 0.16 145)\nrow 2, yours: ${getComputedStyle($("ib-cn-b")).backgroundColor}\nrow 2, spec:  oklch(0.7 0.16 30)`;
  });

  {
    const dlg = $("ib-pe-dlg"), peOut = $("ib-pe-out");
    on("ib-pe-go", () => { try { dlg.showModal(); } catch (e) { say(peOut, "showModal() failed: " + e.message); } });
    if (dlg && peOut) dlg.addEventListener("click", (e) => {
      const p = e.pseudoTarget;
      const kind = p === undefined ? "undefined (this browser has no pseudoTarget)" : p === null ? "null (the click landed on the dialog box itself)" : String(p.type);
      peOut.textContent = `event.target:       <${String(e.target.tagName).toLowerCase()}>\nevent.pseudoTarget: ${kind}`;
      try { dlg.close(); } catch {}
    });

    const rail = $("ib-se-rail"), seOut = $("ib-se-out");
    if (rail && seOut) {
      const lbl = (t) => (t && t.textContent ? `"${t.textContent.trim()}"` : String(t));
      rail.addEventListener("scrollsnapchanging", (e) => { try { seOut.textContent = "scrollsnapchanging: heading for " + lbl(e.snapTargetInline); } catch {} });
      rail.addEventListener("scrollsnapchange", (e) => { try { seOut.textContent = "scrollsnapchange: settled on " + lbl(e.snapTargetInline); } catch {} });
    }

    on("ib-cq-go", () => {
      const btn = $("ib-cq-go");
      if ($("ib-cq-rule")) return;
      try {
        const s = D.createElement("style");
        s.id = "ib-cq-rule";
        s.textContent = "@container (width >= var(--dw)) { .ib-cq-box { background: var(--go); color: var(--cl); border-color: var(--go); } .ib-cq-box .ib-yes { display: inline; } .ib-cq-box .ib-no { display: none; } }";
        ($("cq-var") || D.body).appendChild(s);
        const no = D.querySelector("#ib-cq-box .ib-no");
        if (no) no.textContent = "Rule inserted; the query doesn't match in this browser.";
        if (btn) { btn.disabled = true; btn.textContent = "Rule inserted"; }
      } catch (e) { if (btn) btn.textContent = "Insert failed: " + e.message; }
    });

    wire("ib-vs", (out) => {
      const vp = window.viewport;
      if (!vp || !("segments" in vp)) { out.textContent = "No window.viewport.segments in this browser."; return; }
      const segs = vp.segments;
      if (!segs) { out.textContent = `window.viewport.segments is ${segs}.`; return; }
      const lines = [...segs].map((r, i) => `  ${i}: ${Math.round(r.width)} x ${Math.round(r.height)} at (${Math.round(r.x)}, ${Math.round(r.y)})`);
      out.textContent = `${segs.length} segment${segs.length === 1 ? "" : "s"}:\n${lines.join("\n")}\n(horizontal-viewport-segments: 2) matches: ${matchMedia("(horizontal-viewport-segments: 2)").matches}`;
    });

    wire("ib-dp", (out) => {
      const dp = navigator.devicePosture;
      out.textContent = dp ? `navigator.devicePosture.type: ${dp.type}\n(device-posture: folded) matches: ${matchMedia("(device-posture: folded)").matches}` : "No navigator.devicePosture in this browser.";
    });

    const wk = $("ib-wk-in"), wkOut = $("ib-wk-out");
    if (wk && wkOut) {
      const show = () => { wkOut.textContent = "type=" + wk.type + (wk.value ? ", value=" + wk.value : ""); };
      wk.addEventListener("input", show);
      wk.addEventListener("change", show);
      show();
    }
  }

  wire("ic-br", (out) => {
    if (typeof CompressionStream !== "function") { out.textContent = "No CompressionStream in this browser."; return; }
    const bytes = new TextEncoder().encode(D.documentElement.outerHTML);
    out.textContent = `Compressing ${num(bytes.length)} bytes...`;
    const run = (fmt) => {
      const t0 = performance.now();
      try {
        return new Response(new Blob([bytes]).stream().pipeThrough(new CompressionStream(fmt))).arrayBuffer().then(
          (b) => `  ${fmt}: ${num(b.byteLength)} bytes (${((100 * b.byteLength) / bytes.length).toFixed(1)}%), ${ms(t0)}`,
          (e) => `  ${fmt}: failed, ${e.message}`,
        );
      } catch (e) { return Promise.resolve(`  ${fmt}: ${e.name}: ${e.message}`); }
    };
    run("gzip").then((g) => run("brotli").then((b) => {
      out.textContent = [`This page's live DOM, serialized: ${num(bytes.length)} bytes`, g, b, "", "Level is the engine's choice; the API takes a format and nothing else."].join("\n");
    }));
  });

  wire("ic-tt", (out) => {
    const tt = window.trustedTypes;
    if (!tt) { out.textContent = "No trustedTypes global in this browser."; return; }
    let plain;
    try { D.createElement("div").innerHTML = "<b>plain string</b>"; plain = "accepted (this page doesn't enforce)"; } catch (e) { plain = "refused: " + e.name; }
    out.textContent = [
      "div.innerHTML         wants " + tt.getPropertyType("div", "innerHTML"),
      "iframe srcdoc         wants " + tt.getAttributeType("iframe", "srcdoc"),
      "script src            wants " + tt.getAttributeType("script", "src"),
      "script.textContent    wants " + tt.getPropertyType("script", "textContent"),
      "",
      'isHTML("<b>hi</b>")    ' + tt.isHTML("<b>hi</b>"),
      "default policy        " + (tt.defaultPolicy ? tt.defaultPolicy.name : "none"),
      "plain string to a detached div's innerHTML: " + plain,
    ].join("\n");
  });

  wire("ic-prof", (out) => {
    if (!("Profiler" in window)) { out.textContent = "No Profiler interface in this browser."; return; }
    let p;
    try { p = new window.Profiler({ sampleInterval: 10, maxBufferSize: 100 }); }
    catch (e) { out.textContent = `${e.name}: ${e.message}\n\nThe document has to arrive with\n  Document-Policy: js-profiling\nand this page doesn't send it.`; return; }
    const t0 = performance.now();
    let x = 0; for (let i = 0; i < 2e6; i++) x += i % 7;
    p.stop().then(
      (trace) => { out.textContent = `Constructed and stopped after ${ms(t0)} (busy loop sum ${x}).\nsamples ${trace.samples.length}, frames ${trace.frames.length}, stacks ${trace.stacks.length}`; },
      (e) => { out.textContent = "stop() rejected: " + e.message; },
    );
  });

  wire("ic-ric", (out) => {
    if (!("requestIdleCallback" in window)) { out.textContent = "No requestIdleCallback here.\nnav.js falls back to setTimeout(run, 1500) in this browser."; return; }
    const t0 = performance.now();
    out.textContent = "Queued...";
    requestIdleCallback((d) => { out.textContent = `Ran ${ms(t0)} after the click.\ntimeRemaining()  ${d.timeRemaining().toFixed(1)}ms\ndidTimeout       ${d.didTimeout}`; }, { timeout: 2000 });
  });

  wire("ic-nrr", (out) => {
    const e = performance.getEntriesByType("navigation")[0];
    if (!e) { out.textContent = "No navigation timing entry."; return; }
    const lines = ["navigation type     " + e.type];
    if (!("notRestoredReasons" in e)) lines.push("notRestoredReasons  (not exposed in this browser)");
    else if (e.notRestoredReasons === null) lines.push("notRestoredReasons  null", "", "Expected unless you came Back/Forward and missed bfcache.");
    else lines.push("notRestoredReasons", JSON.stringify(e.notRestoredReasons, null, 2));
    out.textContent = lines.join("\n");
  });

  wire("ic-rt", (out) => {
    const e = performance.getEntriesByType("navigation")[0];
    if (!e) { out.textContent = "No navigation timing entry."; return; }
    out.textContent = [
      "redirectCount   " + e.redirectCount,
      "redirectStart   " + fixed(e.redirectStart),
      "redirectEnd     " + fixed(e.redirectEnd),
      "fetchStart      " + fixed(e.fetchStart),
      "",
      e.redirectCount ? "A same-origin redirect, so every engine shows it." : "No redirect recorded. Load /garage/horizon/ with the slash to see one.",
    ].join("\n");
  });

  wire("ic-ls", (out) => {
    if (!("LayoutShift" in window) || typeof PerformanceObserver !== "function") { out.textContent = "No LayoutShift entries in this browser."; return; }
    let list = [];
    const po = new PerformanceObserver((l) => { list = list.concat(l.getEntries()); });
    po.observe({ type: "layout-shift", buffered: true });
    setTimeout(() => {
      list = list.concat(po.takeRecords());
      po.disconnect();
      let free = 0, input = 0, worst = null;
      for (const s of list) {
        if (s.hadRecentInput) input += s.value; else free += s.value;
        if (!s.hadRecentInput && (!worst || s.value > worst.value)) worst = s;
      }
      let who = "";
      if (worst && worst.sources && worst.sources[0] && worst.sources[0].node) {
        const n = worst.sources[0].node;
        who = n.nodeName.toLowerCase() + (n.id ? "#" + n.id : "") + (typeof n.className === "string" && n.className ? "." + n.className.split(" ")[0] : "");
      }
      out.textContent = [
        "entries                 " + list.length,
        "score without input     " + free.toFixed(4),
        "score after input       " + input.toFixed(4) + " (excluded from CLS)",
        "largest unprompted      " + (worst ? worst.value.toFixed(4) + (who ? ` (${who})` : "") : "none"),
        "",
        "CLS takes the worst session window (5s at most), so it can't exceed the unprompted score.",
      ].join("\n");
    }, 300);
  });

  wire("ic-or", (out) => {
    const ta = $("ic-or-ta");
    if (!ta || typeof ta.createValueRange !== "function") { out.textContent = "No createValueRange() on <textarea> in this browser."; return; }
    const ranges = [], lines = [], box = ta.getBoundingClientRect();
    for (const w of ["Teh", "jumsp", "dgo"]) {
      const i = ta.value.indexOf(w);
      if (i < 0) { lines.push(w + ": not in the text any more"); continue; }
      const r = ta.createValueRange(i, i + w.length), b = r.getBoundingClientRect();
      ranges.push(r);
      lines.push(`${w}: offsets ${r.startOffset}-${r.endOffset}, ${Math.round(b.left - box.left)}px from the left edge, has startContainer: ${"startContainer" in r}`);
    }
    if (typeof Highlight === "function" && window.CSS && CSS.highlights) {
      const h = new Highlight();
      for (const r of ranges) h.add(r);
      CSS.highlights.set("ic-typo", h);
      lines.push("", "Highlighted with ::highlight(ic-typo). Type before a typo; the underline moves.");
    } else lines.push("", "No Custom Highlight API here, so the ranges exist but can't paint.");
    out.textContent = lines.join("\n");
  });

  wire("id-vtt", (out) => {
    if (!("VTTCue" in window)) { out.textContent = "No VTTCue constructor in this browser."; return; }
    const cue = new VTTCue(0, 4, "<v Narrator>Bevels &amp; <b>title bars</b> <c.luna>in blue</c> <00:00:02.000>later</v>");
    const holder = D.createElement("div");
    holder.appendChild(cue.getCueAsHTML());
    out.textContent = `cue.text:\n  ${cue.text}\n\ngetCueAsHTML() serialized:\n  ${holder.innerHTML}\n\nline: ${cue.line}  position: ${cue.position}  align: ${cue.align}`;
  });

  {
    const ptGo = $("id-pt-go"), ptOut = $("id-pt-out");
    let armed = false;
    if (ptGo && ptOut) ptGo.addEventListener("click", () => {
      if (armed) return;
      armed = true;
      ptGo.setAttribute("disabled", "");
      say(ptOut, "Armed. Drag across each pad (a finger shows the difference; a mouse logs the baseline).");
      const lines = [];
      for (const id of ["id-pad-auto", "id-pad-none"]) {
        const pad = $(id);
        if (!pad) continue;
        pad.classList.add("p8");
        let seq = [], moves = 0;
        const flush = (last) => {
          if (moves) seq.push("move×" + moves);
          seq.push(last);
          lines.unshift(`${pad.textContent || id}: ${seq.join(" → ")}`);
          if (lines.length > 6) lines.length = 6;
          say(ptOut, lines.join("\n"));
          seq = []; moves = 0;
        };
        try {
          pad.addEventListener("pointerdown", (e) => { seq = [e.pointerType + " down"]; moves = 0; });
          pad.addEventListener("gotpointercapture", () => { if (moves) { seq.push("move×" + moves); moves = 0; } seq.push("captured"); });
          pad.addEventListener("pointermove", (e) => { if (seq.length && e.buttons) moves++; });
          pad.addEventListener("pointerup", () => { if (seq.length) flush("up"); });
          pad.addEventListener("pointercancel", () => { if (seq.length) flush("CANCEL"); });
        } catch (e) { say(ptOut, "Pointer events threw: " + (e && e.name)); }
      }
    });
  }

  on("id-ib-go", () => {
    const ibRow = $("id-ib-row");
    if (!ibRow) return;
    try {
      if (typeof createImageBitmap !== "function") { ibRow.textContent = "No createImageBitmap here."; return; }
      const cs = getComputedStyle(ibRow);
      const mk = () => { const c = D.createElement("canvas"); c.width = c.height = 256; return c; };
      const mask = mk(), src = mk(), m = mask.getContext("2d"), c = src.getContext("2d");
      if (!m || !c) { ibRow.textContent = "No 2D canvas here."; return; }
      const img = m.createImageData(256, 256), px = img.data;
      for (let y = 0; y < 256; y++) for (let x = 0; x < 256; x++) {
        const dx = x - 128, dy = y - 128;
        px[(y * 256 + x) * 4 + 3] = Math.round(255 * (0.5 + 0.5 * Math.cos((Math.PI * (dx * dx + dy * dy)) / 256)));
      }
      m.putImageData(img, 0, 0);
      m.globalCompositeOperation = "source-in";
      m.fillStyle = cs.getPropertyValue("--f").trim() || "black"; m.fillRect(0, 0, 256, 256);
      c.fillStyle = cs.getPropertyValue("--cx").trim() || "white"; c.fillRect(0, 0, 256, 256);
      c.drawImage(mask, 0, 0);
      ibRow.textContent = "";
      for (const q of ["pixelated", "low", "medium", "high"]) {
        const fig = D.createElement("figure"), cv = D.createElement("canvas"), cap = D.createElement("figcaption");
        cv.width = cv.height = 64; cap.textContent = q;
        fig.append(cv, cap); ibRow.appendChild(fig);
        createImageBitmap(src, { resizeWidth: 64, resizeHeight: 64, resizeQuality: q }).then((bm) => {
          const x2 = cv.getContext("2d");
          if (x2) { x2.imageSmoothingEnabled = false; x2.drawImage(bm, 0, 0); }
          cap.textContent = `${q} · ${bm.width}×${bm.height}`;
          bm.close();
        }, (e) => { cap.textContent = `${q} · rejected (${e && e.name})`; });
      }
    } catch (e) { ibRow.textContent = "Threw: " + (e && e.name); }
  });

  wire("id-an", (out) => {
    if (typeof D.ariaNotify !== "function") { out.textContent = "document.ariaNotify isn't a function here, so nothing was sent."; return; }
    D.ariaNotify("Horizon: this sentence came from ariaNotify, with no live region on the page.");
    out.textContent = `Sent at ${new Date().toLocaleTimeString()}. A running screen reader should have spoken it; nothing else on the page changed.`;
  });

  wire("id-wc", (out) => {
    const rows = [], jobs = [];
    const add = (label, p) => {
      const row = { label, val: "…" };
      rows.push(row);
      jobs.push(Promise.resolve().then(p).then((v) => { row.val = v ? "yes" : "no"; }, (e) => { row.val = "threw " + (e && e.name); }));
    };
    if (window.VideoEncoder) for (const [n, codec] of [["H.264", "avc1.42001f"], ["VP8", "vp8"], ["VP9", "vp09.00.10.08"], ["AV1", "av01.0.04M.08"], ["HEVC", "hvc1.1.6.L93.B0"]]) add("VideoEncoder " + n, () => VideoEncoder.isConfigSupported({ codec, width: 640, height: 480 }).then((r) => r.supported));
    else rows.push({ label: "VideoEncoder", val: "absent" });
    if (window.AudioEncoder) for (const [n, codec] of [["Opus", "opus"], ["AAC", "mp4a.40.2"]]) add("AudioEncoder " + n, () => AudioEncoder.isConfigSupported({ codec, sampleRate: 48000, numberOfChannels: 2 }).then((r) => r.supported));
    else rows.push({ label: "AudioEncoder", val: "absent" });
    if (window.ImageDecoder) for (const t of ["image/jpeg", "image/avif", "image/jxl", "image/webp"]) add("ImageDecoder " + t, () => ImageDecoder.isTypeSupported(t));
    else rows.push({ label: "ImageDecoder", val: "absent" });
    out.textContent = "asking…";
    Promise.all(jobs).then(() => { out.textContent = rows.map((r) => r.label.padEnd(26) + r.val).join("\n"); });
  });

  // ── Interop 2027 index: derive probes from each row's card link + overrides ──
  const headCaps = window.__horizonCaps || { sup: (f) => { try { return !!f(); } catch { return false; } }, state: {} };
  const state = Object.assign({}, headCaps.state, {
    "base-select": headCaps.sup(() => { const el = D.querySelector(".ug"); return !!(el && getComputedStyle(el).appearance === "base-select"); }),
  });
  {
    const NO_PROBE = new Set(["1457", "1393", "1435", "1459", "1351"]);
    const OVERRIDES = {
      1471: () => "streamHTML" in Element.prototype,
      1460: () => CSS.supports("order: sibling-index()"),
      1433: () => CSS.supports("timeline-trigger: none"),
      1430: () => "install" in navigator,
      1419: () => "startViewTransition" in Element.prototype,
      1416: () => "appendHTML" in Element.prototype,
      1412: () => "headingOffset" in HTMLElement.prototype,
      1403: () => CSS.supports("color: random-item(--x, red, blue)") || CSS.supports("color: random-item(--x; red; blue)"),
      1384: () => CSS.supports("transition-behavior: allow-discrete"),
      1336: "sanitizer",
    };
    for (const tr of D.querySelectorAll("#interop-2027 tbody tr:not(.ky)")) {
      const link = tr.querySelector("a[href*='/issues/']");
      const id = link && link.href.match(/issues\/(\d+)/)?.[1];
      const cell = tr.cells[2];
      if (!id || !cell) continue;
      let v = null;
      if (!NO_PROBE.has(id)) {
        const ov = OVERRIDES[id];
        if (typeof ov === "function") v = headCaps.sup(ov);
        else if (typeof ov === "string") v = ov in headCaps.state ? headCaps.state[ov] : null;
        else {
          const card = tr.querySelector("a.c");
          const cap = card && card.getAttribute("href")?.slice(1);
          if (cap && cap in headCaps.state) v = headCaps.state[cap];
        }
      }
      cell.textContent = v === null ? "n/a" : v ? "✓ yes" : "✗ no";
      if (v !== null) cell.className = v ? "y" : "n";
    }
  }

  // ── Live capability chip strip + .no-support + #watch dimming ──
  {
    const LABELS = [
      ["text-box-trim"], ["contrast-color", "contrast-color()"], ["interestfor"], ["anchor-positioning", "anchor-pos"],
      ["scroll-driven", "scroll-anim"], ["popover-hint", "popover=hint"], ["field-sizing"], ["view-transitions", "view-transition"],
      ["base-select"], ["corner-shape"], ["interpolate-size", "calc-size()"], ["scheduler-yield", "scheduler.yield"],
      ["html-in-canvas", "drawElementImage"], ["masonry"], ["jpeg-xl"], ["hdr-agtm", "HDR-AGTM"], ["route-matching", "route-match"],
      ["css-carousel", "CSS carousel"], ["invoker-commands", "command"], ["css-scope", "@scope"], ["custom-highlight", "::highlight()"],
      ["hidden-until-found", "until-found"], ["details-name", "details name"], ["relative-color", "oklch(from)"], ["at-property", "@property"],
      ["starting-style", "@starting-style"], ["light-dark", "light-dark()"], ["dsd", "decl shadow DOM"], ["model", "<model>"],
      ["close-watcher", "CloseWatcher"], ["switch-control", "<input switch>"], ["css-if", "if() · sibling-index()"], ["scroll-state", "scroll-state()"],
      ["reading-flow"], ["doc-pip", "Document PiP"], ["temporal", "Temporal"], ["move-before", "moveBefore()"], ["cross-doc-vt", "cross-doc VT"],
      ["css-shape", "shape()"], ["text-wrap-pretty", "text-wrap:pretty"], ["css-function", "@function"], ["webtransport", "WebTransport"],
      ["sw-static-routing", "SW routing"], ["local-fonts", "local fonts"], ["webgpu", "WebGPU"], ["background-clip-border-area", "border-area"],
      ["text-fit"], ["css-random", "random()"], ["speculation-rules", "speculation"], ["sizes-auto", "sizes=auto"],
      ["gap-decorations", "gap decorations"], ["border-shape"], ["heading-pseudo", ":heading"], ["stretch-sizing", "width:stretch"],
      ["wk-scrollbar", "::-webkit-scrollbar"], ["reference-target", "referenceTarget"], ["scoped-registries", "scoped registries"],
      ["wasm-jspi", "Wasm JSPI"], ["import-text", "import type:text"], ["pq-webcrypto", "ML-DSA"], ["cpu-performance", "cpuPerformance"],
      ["container-timing", "container timing"], ["loaf", "LoAF"], ["accent-color", "AccentColor"], ["caret-shape"],
      ["search-text", "::search-text"], ["revert-rule"], ["attr-type", "attr(type())"], ["text-decoration-inset", "td-inset"],
      ["animation-trigger"], ["scroll-promise", "scroll promise"], ["xslt", "XSLTProcessor"], ["alpha-function", "alpha()"],
      ["color-mix-variadic", "color-mix(3+)"], ["font-width"], ["overflow-anchor", "scroll anchoring"], ["typed-arithmetic", "typed calc()"],
      ["import-retry", "import() retry"], ["navigation-source", ":navigation-source"], ["http-query", "QUERY"],
      ["inherit-fn", "inherit()"], ["ident-fn", "ident()"], ["baseline-source"], ["filter-fn", "filter() image"],
      ["counter-style", "@counter-style"], ["symbols-fn", "symbols()"], ["snap-pair", "snap-type: pair"], ["polygon-round", "polygon(round)"],
      ["box-decoration-break", "box-deco-break"], ["object-view-box"], ["line-clamp"], ["text-size-adjust"],
      ["flex-wrap-balance", "flex-wrap:balance"], ["host-has", ":host(:has())"], ["anchored-cq", "anchored CQ"], ["has-slotted", ":has-slotted"],
      ["pseudo-api", "CSSPseudoElement"], ["link-params", "link-parameters"], ["snap-events", "scrollsnapchange"], ["frame-sizing"],
      ["viewport-segments", "viewport.segments"], ["device-posture", "devicePosture"], ["is-builtins", "is= built-ins"],
      ["input-week", "type=week"], ["brotli-stream", "brotli stream"], ["trusted-types", "Trusted Types"], ["js-profiler", "Profiler"], ["menu-elements", "<menubar>"],
      ["idle-callback", "idle callback"], ["bfcache-reasons", "notRestoredReasons"], ["layout-shift", "LayoutShift"],
      ["opaque-range", "OpaqueRange"], ["svg-targeted", "context-fill"], ["iframe-media-pause", "iframe media pause"],
      ["contact-picker", "Contact Picker"], ["webvtt", "VTTCue"], ["media-toggles", "togglecamera"], ["aria-notify", "ariaNotify()"],
      ["webcodecs", "WebCodecs"], ["webusb", "WebUSB"],
    ];
    const strip = $("caps"), SENTENCE = /^.+?[.!?](?=\s+[^a-z]|$)/;
    const tipFor = (card) => {
      const note = card && card.querySelector(".note");
      if (!note) return "";
      const clone = note.cloneNode(true);
      clone.querySelectorAll(".wk").forEach((b) => b.remove());
      let rest = clone.textContent.replace(/\s+/g, " ").trim(), tip = "";
      while (rest && tip.length < 60) {
        const piece = (rest.match(SENTENCE) || [rest])[0];
        tip = tip ? tip + " " + piece : piece;
        rest = rest.slice(piece.length).trim();
      }
      return tip;
    };
    const frag = D.createDocumentFragment();
    for (const [k, text] of LABELS) {
      const card = D.querySelector(`.demo[data-cap="${k}"]`), c = D.createElement("a");
      c.className = "chip " + (state[k] ? "yes" : "no");
      c.textContent = text || k;
      c.href = "#" + card.id;
      const tip = tipFor(card);
      if (tip) c.title = tip;
      frag.appendChild(c);
    }
    strip.appendChild(frag);
    strip.addEventListener("click", (e) => {
      const a = e.target.closest("a.chip"), t = a && $(a.hash.slice(1));
      if (t) requestAnimationFrame(() => requestAnimationFrame(() => t.scrollIntoView()));
    });
    for (const el of D.querySelectorAll(".demo[data-cap]")) {
      const k = el.getAttribute("data-cap");
      if (k && state[k] === false) el.classList.add("qk");
    }
    for (const el of D.querySelectorAll("#watch li[data-cap]")) {
      const n = el.querySelector(".name");
      if (n) n.style.opacity = state[el.getAttribute("data-cap")] ? "1" : "0.55";
    }
  }

  // ── Pause @property spin off-screen ──
  {
    const el = D.querySelector(".jau");
    if (el) {
      if (!("IntersectionObserver" in window)) el.classList.add("in-view");
      else new IntersectionObserver((es) => es.forEach((e) => el.classList.toggle("in-view", e.isIntersecting)), { rootMargin: "100px" }).observe(el);
    }
  }
})();
