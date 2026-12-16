
/*
  cursor-following tooltip factory. one helper powers both popovers
  (LCD for photos, vinyl for tracks). caller supplies the popover
  element, a CSS selector for hoverable items, the containing root,
  and a render function that returns either an HTML string (LCD) or
  a callback that mutates the popover directly (vinyl).
*/
(() => {
  if (matchMedia("(hover: none)").matches || matchMedia("(pointer: coarse)").matches) return;

  // shared date formatter: accepts Fuji EXIF "YYYY:MM:DD HH:MM:SS"
  // or ISO. output: MM-DD-YYYY, HH:MM in 24-hour local time.
  const fmtDate = (raw) => {
    if (!raw) return "";
    let s = String(raw).trim()
      .replace(/^(\d{4}):(\d{2}):(\d{2})/, "$1-$2-$3")
      .replace(" ", "T");
    // EXIF capture time is a wall clock with no zone. new Date() would read it
    // in the viewer's zone, and a time inside a spring-forward gap (02:30 on a
    // US change day) comes back an hour late, so read the digits as written.
    // A string with a zone is an instant and still goes through Date.
    const wall = !/[zZ]|[+-]\d{2}:?\d{2}$/.test(s) && s.match(/^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})/);
    if (wall) return `${wall[2]}-${wall[3]}-${wall[1]}, ${wall[4]}:${wall[5]}`;
    const d = new Date(s);
    if (isNaN(d)) return "";
    const mm  = String(d.getMonth() + 1).padStart(2, "0");
    const dd  = String(d.getDate()).padStart(2, "0");
    const hh  = String(d.getHours()).padStart(2, "0");
    const min = String(d.getMinutes()).padStart(2, "0");
    return `${mm}-${dd}-${d.getFullYear()}, ${hh}:${min}`;
  };

  // cursor tracking is two CSS custom-property writes per move. the
  // tooltip's CSS positions itself off --x/--y with a clamp() that
  // keeps it on-screen (see the shared `.lcd-tip, .xp-cam-tip,
  // .vinyl-tip { transform }` rule). no rAF, no getBoundingClientRect,
  // no resize listener. the browser batches the custom-property-driven
  // transform to its own frame cadence, and edge-flipping is pure CSS.
  // lighter than the prior rAF + measure() approach in both code and
  // per-move work (no layout reads).
  const place = (tip, e) => {
    tip.style.setProperty("--x", e.clientX + "px");
    tip.style.setProperty("--y", e.clientY + "px");
  };

  function attach({ tip, target, root, render }) {
    let activeSlot = null;

    root.addEventListener("pointerover", (e) => {
      const slot = e.target.closest(target);
      if (!slot || slot === activeSlot) return;
      activeSlot = slot;
      const out = render(slot);
      if (typeof out === "string") tip.innerHTML = out;
      else if (typeof out === "function") out(tip);
      place(tip, e);
      if (!tip.matches(":popover-open")) tip.showPopover();
    });
    root.addEventListener("pointermove", (e) => {
      if (tip.matches(":popover-open")) place(tip, e);
    }, { passive: true });
    root.addEventListener("pointerout", (e) => {
      const stillIn = e.relatedTarget && root.contains(e.relatedTarget);
      if (stillIn) return;
      if (tip.matches(":popover-open")) tip.hidePopover();
      activeSlot = null;
    });
  }

  // SVG histogram with RGB + luminance channels. input is either a JSON
  // string (from a data-histogram attr) or an object: { l, r, g, b },
  // each a 64-int array of values 0..100. luminance renders as a filled
  // polygon (closes to baseline); R/G/B render as colored polylines.
  // colors are set per-skin via CSS (.luma/.r/.g/.b classes).
  // histograms live ONCE here (keyed by photo stem) instead of duplicated
  // across every demo's data-histogram attr; renderHistogramSvg takes the object.
  const HIST = {
    "XT508687": {"l":[37,100,53,18,19,35,31,18,13,10,11,9,6,5,4,3,3,3,2,2,2,2,2,2,2,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"r":[100,80,18,13,29,32,17,16,10,8,7,7,7,7,7,6,5,5,4,3,2,2,2,2,2,2,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"g":[27,100,88,23,25,29,37,24,19,15,12,10,6,5,5,4,3,3,3,2,2,2,2,2,2,2,1,1,1,1,1,1,1,1,1,1,1,1,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"b":[24,100,78,24,13,23,20,10,8,7,4,3,2,2,2,2,1,1,1,1,1,1,1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]},
    "XT508940": {"l":[20,65,100,59,53,52,48,55,54,52,36,38,38,30,47,61,40,31,30,35,42,44,49,56,60,65,74,77,72,57,39,21,10,8,8,7,8,9,11,14,19,19,7,6,9,7,7,8,10,5,4,2,2,0,0,0,0,0,0,0,0,0,0,0],"r":[10,45,78,92,74,40,36,33,27,25,24,19,22,26,28,30,30,42,50,44,45,52,59,52,49,47,50,54,57,62,61,64,73,82,93,100,88,76,67,47,36,20,13,12,12,13,11,13,20,13,12,11,13,16,19,9,1,0,0,0,0,0,0,0],"g":[21,63,100,75,46,36,41,38,19,20,19,14,15,19,19,18,18,21,26,28,31,37,41,43,47,52,46,34,24,12,7,5,4,4,4,4,5,5,7,9,10,12,5,4,5,5,5,5,6,3,3,1,1,0,0,0,0,0,0,0,0,0,0,0],"b":[64,100,81,59,49,32,30,36,42,30,24,23,25,27,36,44,48,45,35,20,11,5,4,4,3,4,3,3,3,3,2,2,2,2,2,2,2,2,3,3,3,3,4,3,2,3,3,4,4,4,2,1,0,0,0,0,0,0,0,0,0,0,0,0]},
    "XT508756": {"l":[0,0,0,10,35,54,53,98,99,100,89,71,45,32,30,27,22,20,16,10,9,8,8,9,8,8,7,7,8,8,8,7,7,8,8,9,9,9,10,10,10,9,9,9,10,11,9,8,7,6,5,5,6,5,5,4,5,1,1,0,0,0,0,0],"r":[0,0,13,63,71,100,64,37,25,17,11,9,10,9,8,8,8,5,4,4,3,3,3,3,3,3,3,3,3,3,4,4,4,3,3,4,4,4,4,5,5,5,5,4,5,5,5,6,7,8,7,4,4,2,1,1,0,0,0,0,0,0,0,0],"g":[0,0,0,6,21,55,49,60,100,99,99,89,68,62,48,36,30,26,26,20,16,14,13,12,11,9,9,9,10,11,10,9,10,11,11,11,11,12,12,12,11,10,10,11,10,10,9,9,6,5,5,6,5,6,4,5,5,5,1,1,0,0,0,0],"b":[0,0,0,0,11,22,43,51,58,90,100,90,80,71,56,50,47,37,32,31,24,19,19,18,15,13,12,11,10,10,11,11,11,12,12,12,14,13,12,11,10,10,10,9,9,8,7,7,6,6,6,6,6,4,3,5,6,8,3,5,10,5,0,0]}
  };

  const renderHistogramSvg = (raw) => {
    if (!raw) return "";
    let h;
    try { h = typeof raw === "string" ? JSON.parse(raw) : raw; } catch { return ""; }
    if (!h || !Array.isArray(h.l) || !h.l.length) return "";

    const yFor = v => (32 - (Math.max(0, Math.min(100, v)) * 30) / 100).toFixed(1);
    const points = arr => arr.map((v, i) => `${i},${yFor(v)}`).join(" ");
    const n = h.l.length;

    const luma = `<polygon class="luma" points="0,32 ${points(h.l)} ${n - 1},32"/>`;
    const r = Array.isArray(h.r) ? `<polyline class="r" points="${points(h.r)}"/>` : "";
    const g = Array.isArray(h.g) ? `<polyline class="g" points="${points(h.g)}"/>` : "";
    const b = Array.isArray(h.b) ? `<polyline class="b" points="${points(h.b)}"/>` : "";

    return `<svg class="hist-svg" viewBox="0 0 ${n - 1} 32" preserveAspectRatio="none">${luma}${r}${g}${b}</svg>`;
  };

  // focal length is stored as the 35mm-equivalent (FocalLengthIn35mmFormat
  // from exiftool), so "53 mm" on an APS-C body is the FF-equivalent
  // field of view, not the physical lens focal length (which is already
  // visible in the lens model: XF35mmF1.4 R). marker makes that explicit
  // so readers don't see two conflicting focal numbers.
  const fmtFocal = (raw) => {
    if (!raw) return "";
    return String(raw).replace(/\s+mm$/i, " mm") + " FF";
  };

  // small flash bolt icon shown when the EXIF Flash tag matches
  // "Fired" or "On" (the standard strings exiftool emits when the
  // flash actually went off). the bolt terminates in a downward
  // arrowhead (the camera auto-flash glyph) and stays legible at
  // ~12px where a plain zigzag turns to mush. currentColor lets each tooltip
  // skin pick its own bolt color via CSS. the icon doesn't render
  // at all when the flash didn't fire. its presence IS the
  // indicator.
  const flashBolt = (raw) => {
    if (!raw || !/\bFired\b|\bOn\b/i.test(raw)) return "";
    return `<span class="flash-bolt" title="${raw.replace(/"/g, "&quot;")}"><svg viewBox="0 0 12 16" width="11" height="14"><path d="M10 1 L4 1 L2 9 L6 9 L3 15 L11 7 L7 7 Z" fill="currentColor"/></svg></span>`;
  };

  // Fuji LCD: build readout from real data-* attrs. data-histogram is
  // a JSON blob with {l, r, g, b} channel arrays; renderHistogramSvg
  // parses it directly.
  const renderFujiLCD = (slot) => {
    const a = slot.dataset;
    // HTML dataset names map data-chr-b → chrB (camelCase). bracket
    // access by the dashed form returns undefined; was rendering as
    // the literal string "undefined" before this fix.
    const cells = [
      ["FILM",  a.film],  ["WB",    a.wb],
      ["CHR",   a.chr],   ["CHR-B", a.chrB],
      ["H-Tn",  a.htn],   ["S-Tn",  a.stn],
      ["COL",   a.col],   ["GRN",   a.grn],
    ].map(([l, v]) => `<div class="cell"><span class="label">${l}</span><span class="val">${v || "—"}</span></div>`).join("");
    // camera + lens summary line. abbreviate "FUJIFILM" to "FUJI" to
    // fit the 240px-wide LCD comfortably. focal length is the FF
    // equivalent (see fmtFocal), shown with an "FF" suffix so it
    // doesn't look like a second physical focal length next to the
    // lens model's "35mm".
    const body = (a.camera || "").replace(/^FUJIFILM\b/, "FUJI");
    const lensLine = [body, a.lens, fmtFocal(a.focal)].filter(Boolean).join(" · ");
    return `
      <div class="histogram">${renderHistogramSvg(HIST[a.stem])}</div>
      <div class="body">
        <div class="stem">${a.stem}.jpg ${flashBolt(a.flash)}</div>
        <div class="meta-line">${fmtDate(a.date)} &middot; ${a.dims}</div>
        ${lensLine ? `<div class="meta-line">${lensLine}</div>` : ""}
        <div class="exposure">S.S.${a.ss}  ${a.aper}  ISO${a.iso}</div>
        <div class="ev-comp">&boxbox; ${a.ev} EV</div>
        <div class="recipe-grid">${cells}</div>
        <div class="footer-row"><span>1/2</span><span>&blacktriangle; NEXT</span><span>DISP BACK</span></div>
      </div>
    `;
  };

  // XP-skinned camera readout: same content as Fuji LCD, XP visual
  // vocabulary. data-* attrs use human-readable values (e.g. "Strong"
  // not "STR") since the panel isn't pretending to be a tiny LCD.
  const renderXpCam = (slot) => {
    const a = slot.dataset;
    // chrome FX has two channels (main + blue). when one is "Off" /
    // "OFF" it means no effect on that channel, so render the active
    // ones only and omit the inactive parts. avoids "Strong / blue Off"
    // reading as if both are active.
    const isOn = v => v && !/^off$/i.test(v);
    const chromeBlue = a.chrB;
    const chromeParts = [];
    if (isOn(a.chr))      chromeParts.push(a.chr);
    if (isOn(chromeBlue)) chromeParts.push(`blue ${chromeBlue}`);
    const chromeVal = chromeParts.length ? chromeParts.join(" · ") : "off";

    // lens summary: lens model first, then focal length labeled with
    // FF to mark that exiftool's FocalLengthIn35mmFormat is the
    // 35mm-equivalent (not the physical focal length, which the lens
    // model already states).
    const lensSummary = [a.lens, fmtFocal(a.focal)].filter(Boolean).join(" · ");
    const rows = [
      ["Body",       a.camera],
      ["Lens",       lensSummary],
      ["Film",       a.film],
      ["Dyn. range", a.dr],
      ["White bal",  a.wb],
      ["Chrome FX",  chromeVal],
      ["Grain",      a.grn],
      ["Tones",      `H ${a.htn}  S ${a.stn}`],
      ["Color",      a.col],
    ].filter(([_, v]) => v && v !== "undefined")
     .map(([k, v]) => `<dt>${k}</dt><dd>${v}</dd>`).join("");
    return `
      <div class="header"><span>${a.stem}.jpg</span>${flashBolt(a.flash)}</div>
      <div class="histogram-frame">${renderHistogramSvg(HIST[a.stem])}</div>
      <div class="body">
        <div class="exposure">${a.ss}  ${a.aper}  ISO ${a.iso}</div>
        <div class="meta-strip">${a.ev} EV &middot; ${a.dims}</div>
        <dl class="recipe-rows">${rows}</dl>
      </div>
      <div class="footer"><span>${fmtDate(a.date)}</span><span>EXIF</span></div>
    `;
  };

  // Vinyl: don't re-render the whole tooltip, just swap the <img> src
  // on the cover. data-art carries a real Spotify CDN URL per track.
  const renderVinyl = (slot) => (tip) => {
    const img = tip.querySelector(".cover img");
    const url = slot.dataset.art;
    if (img && url) img.src = url;
  };

  attach({
    tip:    document.getElementById("photo-tip"),
    target: ".fuji-slot",
    root:   document.getElementById("photo-row"),
    render: renderFujiLCD,
  });
  attach({
    tip:    document.getElementById("xp-cam-tip"),
    target: ".xp-cam-slot",
    root:   document.getElementById("xp-cam-row"),
    render: renderXpCam,
  });
  // Luna balloon: simple track tooltip, title + artist, text only.
  const esc = (v) => String(v == null ? "" : v).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
  const renderBalloon = (slot) => {
    const title  = slot.querySelector(".title")?.textContent || "";
    const artist = slot.querySelector(".artist")?.textContent || "";
    return `<div class="bln-title">${esc(title)}</div>` +
           `<div class="bln-artist">${esc(artist)}</div>` +
           `<div class="bln-meta">in the aadhar.sh rotation</div>`;
  };

  attach({
    tip:    document.getElementById("track-tip"),
    target: "li[data-art]",
    root:   document.getElementById("track-row"),
    render: renderVinyl,
  });
  attach({
    tip:    document.getElementById("balloon-tip"),
    target: "li",
    root:   document.getElementById("balloon-row"),
    render: renderBalloon,
  });
})();
