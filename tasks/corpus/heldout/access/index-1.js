
/* /access — the graph is a VIEW over the table in this document, never a second
   copy of it. Parsing the DOM rather than shipping a JSON twin means the flat
   table is the only source: it feeds the markdown twin, it survives with
   scripting off, and a node can't drift between the two representations because
   there is only one. All authored prose lives in that table or in a FLAVORTEXT
   region above; nothing in this script holds copy that isn't derived. */
(function(){
  var table = document.getElementById("devs");
  if (!table) return;

  var BRANCHES = [
    ["perception",   "Perception",   "getting the world in"],
    ["declared",     "Declared surfaces", "what the world says about itself"],
    ["cognition",    "Cognition",    "thinking about it"],
    ["manipulation", "Manipulation", "acting on things"],
    ["feedback",     "Feedback",     "learning what happened"],
    ["expression",   "Expression",   "handing it back"],
    ["authority",    "Authority",    "being allowed to"]
  ];
  var TIERS = [
    "0 · reads what it's handed",
    "1 · reads the world",
    "2 · changes its own machine",
    "3 · changes someone else's",
    "4 · spends",
    "5 · moves atoms"
  ];
  var STATE = {
    shipped:  ["installed", "the driver is loaded and something depends on it"],
    partial:  ["yellow bang", "it works, and it works badly enough to matter"],
    frontier: ["unknown device", "present on the bus, no driver installed"],
    passed:   ["disabled", "built, and then the ecosystem switched it off"],
    phantom:  ["not present", "describable, attached to nothing. speculative"]
  };
  var ORDER = ["shipped", "partial", "frontier", "passed", "phantom"];

  /* The timeline's origin is the month the whole board starts: ChatGPT, Nov 2022.
     NOW is the right edge. Anything earlier than the origin lands in a separate
     pre-2022 bucket behind an axis break rather than squashing 15 years of axis
     into the left margin for the sake of two nodes. */
  var ORIGIN_Y = 2022, ORIGIN_M = 11, NOW = 45;   /* NOW = Aug 2026 */
  var MONTHS = ["Jan","Feb","Mar","Apr","May","Jun","Jul","Aug","Sep","Oct","Nov","Dec"];
  function monthIndex(seen){
    var m = /^(\d{4})(?:-(\d{2}))?$/.exec(seen || "");
    if (!m) return null;
    /* A year-only date anchors mid-year. The node says so with a ~ so the
       position is never read as a claim about the month. */
    return (+m[1] - ORIGIN_Y) * 12 + ((m[2] ? +m[2] : 7) - ORIGIN_M);
  }

  /* --- read the table ------------------------------------------------- */
  var NODES = [], BY_ID = {};
  Array.prototype.forEach.call(table.tBodies[0].rows, function(tr){
    var cells = tr.cells;
    var flags = (tr.dataset.flags || "").split(",").filter(Boolean);
    var n = {
      id:      tr.dataset.id,
      name:    cells[0].textContent.trim(),
      branch:  tr.dataset.branch,
      tier:    +tr.dataset.tier,
      seen:    tr.dataset.seen || "",
      month:   monthIndex(tr.dataset.seen),
      approx:  /^\d{4}$/.test(tr.dataset.seen || ""),
      status:  tr.dataset.status,
      state:   cells[1].textContent.trim(),
      seenLab: cells[3].textContent.trim(),
      deps:    (tr.dataset.deps || "").split(",").filter(Boolean),
      rivals:  (tr.dataset.rivals || "").split(",").filter(Boolean),
      needs:   cells[4].textContent.trim(),
      why:     cells[5].textContent.trim(),
      exText:  cells[6].textContent.trim(),
      conf:    tr.dataset.confidence || "",
      links:   Array.prototype.map.call(cells[6].querySelectorAll("a"), function(a){
                 return { text: a.textContent, href: a.getAttribute("href") };
               }),
      untrusted: flags.indexOf("untrusted") > -1,
      authority: flags.indexOf("authority") > -1,
      junction:  flags.indexOf("junction") > -1,
      row:     tr
    };
    /* Blocker and bet are authored inline behind bold labels so the flat table
       and the markdown twin read as prose. Split them back out for the UI, last
       label first so an earlier one can't swallow a later one. */
    /* Costs is cut FIRST because it is authored last in the cell. Each cut slices
       why down to the text before the label, so the labels have to come off in
       reverse order of where they appear in the prose. */
    ["Costs:", "Bet:", "Passed over because:", "In the way:"].forEach(function(label){
      var cut = n.why.indexOf(label);
      if (cut < 0) return;
      var key = label === "Bet:" ? "bet" : (label === "Costs:" ? "costs" : "blocker");
      n[key] = n.why.slice(cut + label.length).trim();
      if (key === "blocker") n.blockerLabel = label.replace(":", "");
      n.why = n.why.slice(0, cut).trim();
    });
    if (n.status === "phantom") tr.classList.add("ph");
    NODES.push(n); BY_ID[n.id] = n;
  });

  /* Rivalry is symmetric but authored once, so mirror it. A rival is not a
     prerequisite: it is the other branch you did not spend the points on. Whoever
     invests in pixels stops maintaining verb dictionaries, statistical retrieval
     made authored structure unnecessary, and a protocol beat a description. Those
     are the zero-sum picks on this board and they need their own edge type,
     because drawing them as dependencies would say the opposite of what is true. */
  NODES.forEach(function(n){
    n.rivals.forEach(function(r){
      var o = BY_ID[r];
      if (o && o.rivals.indexOf(n.id) === -1) o.rivals.push(n.id);
    });
  });
  /* one entry per unordered pair, so an edge is drawn once rather than twice */
  var RIVALRIES = [];
  NODES.forEach(function(n){
    n.rivals.forEach(function(r){
      if (n.id < r) RIVALRIES.push([n.id, r]);
    });
  });

  /* the prerequisite chain, for the "some branches are sequential" reading:
     every node you must already have before this one is reachable. */
  function chainOf(n, seen){
    seen = seen || {};
    n.deps.forEach(function(d){
      if (seen[d] || !BY_ID[d]) return;
      seen[d] = true;
      chainOf(BY_ID[d], seen);
    });
    return Object.keys(seen);
  }

  /* --- state ------------------------------------------------------------ */
  var mode = "blast", filter = "all", injecting = false, selected = null, showHidden = false, tradeoffs = true;
  var visible = function(){
    return NODES.filter(function(n){ return showHidden || n.status !== "phantom"; });
  };
  var passesFilter = function(n){
    if (filter === "all") return true;
    if (filter === "gaps") return n.status !== "shipped";
    return n.status === filter;
  };
  /* The filter COLLAPSES the graph rather than dimming it. At 39 nodes dimming was
     fine and kept spatial memory between states; at 53 it means scrolling past
     thirty greyed boxes to find the eight lit ones, which is the opposite of what
     a filter is for. The device tree on the left stays unfiltered and dims
     instead, so it remains a stable full inventory — which is how the real
     console behaves: the tree is what you have, the pane is what you asked for.
     Injection mode ignores the filter outright, because the flow routes through
     the context window and a filter that excludes it would draw nothing at all. */
  var canvasList = function(){
    return injecting ? visible() : visible().filter(passesFilter);
  };

  /* --- layout ---------------------------------------------------------- */
  var COL_W = 142, NODE_W = 132, NODE_H = 40, ROW_H = 52, HEAD_H = 26,
      BAND_HEAD = 15, BAND_PAD = 6, LEFT = 4;

  /* blast radius: branch columns, tier bands. BAND_HEAD is a label strip, because
     a band label drawn at its own top-left is painted over by the first column's
     node boxes and every tier reads as a bare number. */
  function blastLayout(list){
    var bands = [], y = HEAD_H;
    TIERS.forEach(function(label, tier){
      var stacks = BRANCHES.map(function(b){
        return list.filter(function(n){ return n.tier === tier && n.branch === b[0]; });
      });
      var tall = stacks.reduce(function(m, s){ return Math.max(m, s.length); }, 0);
      if (!tall) return;
      stacks.forEach(function(stack, bi){
        stack.forEach(function(n, i){
          n.x = LEFT + bi * COL_W + (COL_W - NODE_W) / 2;
          n.y = y + BAND_HEAD + i * ROW_H;
        });
      });
      bands.push({ label: label, y: y, h: tall * ROW_H + BAND_HEAD + BAND_PAD, alt: tier % 2 === 1 });
      y += tall * ROW_H + BAND_HEAD + BAND_PAD;
    });
    return { kind: "blast", bands: bands, width: LEFT * 2 + BRANCHES.length * COL_W, height: y + 6 };
  }

  /* timeline: a real month axis. Three regions left to right — pre-2022 behind an
     axis break, the dated span Nov 2022 to now, then the speculative region for
     nodes with no date at all. Lanes are branches; inside a lane boxes greedily
     pack into rows so a 148px box on a ~16px-per-month axis cannot cover its
     neighbours. Lane heights vary, which is the honest shape: Perception is
     genuinely the crowded branch. */
  /* Both side regions must be at least NODE_W wide. At 116 the pre-2022 bucket
     centred a 148px box at x=-12 and clipped "Jun 2011" off the left edge of the
     canvas. LANE_HEAD is the same fix the tier bands needed: a label strip above
     each lane, because a lane label drawn beside its own row gets painted over by
     the first node box in it. */
  var PRE_X = 4, PRE_W = 156, GAP = 16, AXIS_W = 648, SPEC_GAP = 18, SPEC_W = 156, LANE_HEAD = 14;
  function timeLayout(list){
    var axisX = PRE_X + PRE_W + GAP;
    var specX = axisX + AXIS_W + SPEC_GAP;
    var span = AXIS_W - NODE_W;
    var lanes = [], y = 36;
    BRANCHES.forEach(function(b){
      var mine = list.filter(function(n){ return n.branch === b[0]; });
      mine.forEach(function(n){
        if (n.month === null)    n.x = specX + (SPEC_W - NODE_W) / 2;
        else if (n.month < 0)    n.x = PRE_X + (PRE_W - NODE_W) / 2;
        else                     n.x = axisX + Math.max(0, Math.min(1, n.month / NOW)) * span;
      });
      mine.sort(function(a, c){ return a.x - c.x; });
      var ends = [];
      mine.forEach(function(n){
        var r = 0;
        while (ends[r] !== undefined && ends[r] > n.x - 6) r++;
        ends[r] = n.x + NODE_W;
        n.row = r;
      });
      var rows = Math.max(1, ends.length);
      mine.forEach(function(n){ n.y = y + LANE_HEAD + n.row * ROW_H; });
      lanes.push({ label: b[1], y: y, h: rows * ROW_H + LANE_HEAD + 6 });
      y += rows * ROW_H + LANE_HEAD + 6;
    });
    return { kind: "time", lanes: lanes, axisX: axisX, specX: specX, span: span,
             width: specX + SPEC_W + 4, height: y + 6 };
  }

  /* --- svg pieces ------------------------------------------------------- */
  // ' is escaped as well as ", because this page writes SINGLE-quoted attributes
  // (href='…' in the example links). An escaper that only knows double quotes is
  // a breakout waiting for whoever next puts a value in the other kind of quote.
  function esc(s){ return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&#39;"); }
  /* Blockers and bets are authored mid-sentence, after a bold label in the table
     prose, so most start lowercase. Wherever one is lifted out under its own
     heading it has to read as a sentence again. */
  function sentence(s){ return s ? s.charAt(0).toUpperCase() + s.slice(1) : s; }
  var cx = function(n){ return n.x + NODE_W / 2; };
  var cy = function(n){ return n.y + NODE_H / 2; };

  function glyph(status){
    if (status === "partial")  return '<g class="gl gl-warn"><path d="M6 0 12 10H0Z"/><rect x="5.3" y="3.4" width="1.4" height="3.7"/><rect x="5.3" y="7.7" width="1.4" height="1.4"/></g>';
    if (status === "frontier") return '<g class="gl gl-unk"><circle cx="6" cy="6" r="5.6"/><text x="6" y="9.3" text-anchor="middle">?</text></g>';
    if (status === "passed")   return '<g class="gl gl-off"><path d="M1.6 1.6 10.4 10.4M10.4 1.6 1.6 10.4"/></g>';
    if (status === "phantom")  return '<g class="gl gl-ghost"><circle cx="6" cy="6" r="5.4"/></g>';
    return "";
  }
  /* a generic chip, so a node reads as hardware rather than as a bullet */
  function chip(status){
    return '<g class="s-' + status + '"><rect class="chip" x="0" y="1.5" width="13" height="10" rx="1"/>' +
      '<rect class="chip-in" x="2.6" y="4" width="7.8" height="5.5"/>' +
      '<rect class="chip" x="3" y="0" width="1.2" height="1.6"/><rect class="chip" x="8.8" y="0" width="1.2" height="1.6"/>' +
      '<rect class="chip" x="3" y="11.4" width="1.2" height="1.6"/><rect class="chip" x="8.8" y="11.4" width="1.2" height="1.6"/></g>';
  }
  function curve(a, b){
    var x1 = cx(a), y1 = cy(a), x2 = cx(b), y2 = cy(b), m = (y1 + y2) / 2;
    return "M" + x1 + " " + y1 + "C" + x1 + " " + m + " " + x2 + " " + m + " " + x2 + " " + y2;
  }
  /* two lines of name inside the box, split on the last word that fits */
  function wrapName(n){
    var words = n.name.split(" "), lines = [""], limit = 19;
    words.forEach(function(w){
      var probe = lines[lines.length - 1] ? lines[lines.length - 1] + " " + w : w;
      if (probe.length > limit && lines.length < 2) lines.push(w);
      else lines[lines.length - 1] = probe;
    });
    return lines.map(function(t, i){
      return '<text class="nm" x="' + (n.x + 22) + '" y="' + (n.y + 15 + i * 11) + '">' + esc(t) + "</text>";
    }).join("");
  }

  var canvas = document.getElementById("canvas");
  var head = document.getElementById("colhead");
  var board = canvas.parentNode;

  /* --- scale ------------------------------------------------------------
     The board is authored once, in user units, and DISPLAYED at whatever size
     the box allows. It used to carry width and height attributes equal to its
     own viewBox, which pinned it at 1:1 forever: on a 1920 screen the canvas was
     1188px wide and the graph drew 1002 of them, so the biggest display anyone
     would ever point at this page bought nothing at all.

     Three scales, because one does not exist. The board is 1002 by 1385 and a
     screen is 16:9, so fitting all of it puts a node label near 5px. `fill`
     spends the width instead and lets the tiers scroll, which is the trade that
     keeps the labels readable at the back of a room. */
  var zoom = "fill";
  var GW = 0, GH = 0, HV = 0;
  var split = document.querySelector(".mmc-split"),
      pane = document.querySelector(".window>.content"),
      statusBar = document.getElementById("status"),
      legend = document.querySelector(".legend");

  /* THE SPLIT'S HEIGHT IS MEASURED, and the CSS clamp above is only what holds
     until this runs. A constant cannot survive here: the built page carries an
     Explorer task rail and an address bar that the readable tree does not, both
     injected at build time, so a number tuned against `bun run dev` is short by
     a row in production and pushes the status bar off the bottom. That is a
     difference no amount of care in a stylesheet can see.

     Read from the scroll ORIGIN rather than from the viewport, so a reader who
     has scrolled the essay does not get a resized board as a souvenir. */
  function fitSplit(){
    if (!split || !pane) return;
    var top = split.getBoundingClientRect().top - pane.getBoundingClientRect().top + pane.scrollTop;
    var reserve = (statusBar ? statusBar.offsetHeight : 22) + (legend ? legend.offsetHeight : 16) + 20;
    var avail = pane.clientHeight - top - reserve;
    split.style.height = Math.max(300, Math.min(1180, Math.round(avail))) + "px";
  }

  function syncScale(){
    var g = canvas.querySelector("svg.graph"), h = head.firstChild;
    if (!g || !GW) return;
    /* before the scale, because it is what decides the box the scale fits into.
       It cannot feed back: the split's top is fixed by what sits above it. */
    fitSplit();
    var w;
    /* Closed form on purpose. The head strip scales with the board, so a fit that
       measured the canvas would be measuring a height its own answer changes.
       Solving w*GH/GW + w*HV/GW <= boardH once avoids the loop entirely. */
    if (zoom === "fit")       w = Math.min(canvas.clientWidth, board.clientHeight * GW / (GH + HV));
    else if (zoom === "100")  w = GW;
    else                      w = canvas.clientWidth;
    w = Math.max(160, Math.round(w));
    g.setAttribute("width", w);
    g.setAttribute("height", Math.round(w * GH / GW));
    if (h) { h.setAttribute("width", w); h.setAttribute("height", Math.round(w * HV / GW)); }
  }

  function draw(){
    var list = canvasList();
    var box = mode === "time" ? timeLayout(list) : blastLayout(list);
    /* hs is the strip above the board: whatever a reader needs while scrolled
       past it. Those marks are BUILT here rather than duplicated, so the board
       never carries a second copy of its own column heads. */
    var hs = "";
    var s = '<svg class="graph" viewBox="0 0 ' + box.width + ' ' + box.height + '" width="' + box.width +
            '" height="' + box.height + '" role="img" aria-label="Dependency graph of ' + list.length +
            ' flavors of model access, arranged by ' + (mode === "time" ? "date" : "blast radius") + '">' +
            '<defs><marker id="rv" viewBox="0 0 6 6" refX="3" refY="3" markerWidth="5" markerHeight="5" orient="auto">' +
            '<circle cx="3" cy="3" r="2.4" fill="#b8860b"/></marker></defs>';

    if (box.kind === "blast") {
      box.bands.forEach(function(b){
        s += '<g class="band' + (b.alt ? " alt" : "") + '"><rect x="0" y="' + b.y + '" width="' + box.width + '" height="' + b.h + '"/>' +
             '<text x="6" y="' + (b.y + 11) + '">' + esc(b.label) + '</text></g>' +
             '<line class="bandline" x1="0" y1="' + b.y + '" x2="' + box.width + '" y2="' + b.y + '"/>';
      });
      HV = HEAD_H;
      hs = '<g class="colhead">';
      BRANCHES.forEach(function(b, i){
        hs += '<text x="' + (LEFT + i * COL_W + COL_W / 2) + '" y="17" text-anchor="middle">' + esc(b[1]) + '</text>';
      });
      hs += "</g>";
    } else {
      var ax = box.axisX, sp = box.span;
      /* The MONTH AXIS is what the strip carries in this mode, and it is the
         stronger case of the two: a year label that has scrolled off leaves a
         node sitting at an x coordinate that means nothing. Rects and gridlines
         stay on the board; only the captions and the ruler move up. */
      HV = 34;
      s += '<g class="region"><rect x="' + PRE_X + '" y="30" width="' + PRE_W + '" height="' + (box.height - 34) + '"/></g>';
      s += '<g class="region spec"><rect x="' + box.specX + '" y="30" width="' + SPEC_W + '" height="' + (box.height - 34) + '"/></g>';
      hs = '<g class="region"><text x="' + (PRE_X + 3) + '" y="30">before 2022</text></g>' +
           '<g class="region spec"><text x="' + (box.specX + 3) + '" y="30">not yet · speculative</text></g>';
      /* the axis break: two slashes, so the left bucket is never misread as 2022 */
      var bx = PRE_X + PRE_W + GAP / 2;
      hs += '<path class="brk" d="M' + (bx - 3) + ' 34 l6 -9M' + (bx + 1) + ' 34 l6 -9"/>';
      hs += '<g class="axis"><line x1="' + ax + '" y1="33" x2="' + (ax + AXIS_W) + '" y2="33"/>';
      s += '<g class="axis">';
      for (var yr = 2023; yr <= 2026; yr++) {
        var mi = (yr - ORIGIN_Y) * 12 + (1 - ORIGIN_M);
        var tx = ax + (mi / NOW) * sp;
        s += '<line x1="' + tx + '" y1="0" x2="' + tx + '" y2="' + (box.height - 4) + '" stroke="#e0e4ee"/>';
        hs += '<text x="' + (tx + 3) + '" y="30">' + yr + '</text>';
      }
      s += "</g>";
      /* The origin sits two months left of the 2023 tick, so its label cannot share
         a baseline with the year ticks. It gets the row above instead. */
      hs += '<text x="' + ax + '" y="17">Nov 2022</text></g>';
      var nx = ax + sp;
      s += '<line class="nowline" x1="' + nx + '" y1="0" x2="' + nx + '" y2="' + (box.height - 4) + '"/>' +
           '<text class="nowline-lab" x="' + (nx - 20) + '" y="' + (box.height - 6) + '">now</text>';
      hs += '<line class="nowline" x1="' + nx + '" y1="20" x2="' + nx + '" y2="34"/>';
      s += '<g class="lane">';
      box.lanes.forEach(function(l){
        s += '<line class="bandline" x1="0" y1="' + l.y + '" x2="' + box.width + '" y2="' + l.y + '"/>' +
             '<text x="6" y="' + (l.y + 10) + '">' + esc(l.label) + "</text>";
      });
      s += "</g>";
    }

    /* dependency edges, drawn under the devices. Both ends must be on screen. */
    var shown = {};
    list.forEach(function(n){ shown[n.id] = true; });
    list.forEach(function(n){
      n.deps.forEach(function(d){
        var p = BY_ID[d];
        if (!p || !shown[d]) return;
        var lit = selected && (selected === n.id || selected === d);
        s += '<path class="edge' + (lit ? " lit" : "") + '" d="' + curve(p, n) + '"/>';
      });
    });

    /* rivalry edges: the zero-sum picks. Drawn as a two-headed amber line so they
       cannot be misread as prerequisites, which point one way and mean the
       opposite thing. Only drawn when both ends survive the current filter. */
    if (tradeoffs) {
      RIVALRIES.forEach(function(pair){
        if (!shown[pair[0]] || !shown[pair[1]]) return;
        var a = BY_ID[pair[0]], b = BY_ID[pair[1]];
        s += '<path class="rival" d="' + curve(a, b) + '" marker-start="url(#rv)" marker-end="url(#rv)"/>';
      });
    }

    /* the injection flow. NOT dependency edges: untrusted tokens and privileged
       actions never meet through the graph, they meet in the context window, so
       that is the only honest shape to draw. */
    var hub = BY_ID.ctx;
    if (hub && shown.ctx) {
      list.forEach(function(n){
        if (n.untrusted && n !== hub) s += '<path class="flow" d="' + curve(n, hub) + '"/>';
        if (n.authority) s += '<path class="flow" d="' + curve(hub, n) + '"/>';
      });
    }

    list.forEach(function(n){
      var cls = "dev st-" + n.status +
                (selected === n.id ? " sel" : "") + (injecting && n.junction ? " junction" : "");
      var label = n.name + ". " + n.state + ", " + n.seenLab +
                  (n.blocker ? ". In the way: " + n.blocker : "") + (n.bet ? ". Bet: " + n.bet : "");
      s += '<g class="' + cls + '" data-id="' + esc(n.id) + '" tabindex="0" role="button" aria-label="' + esc(label) + '">' +
           '<rect class="box" x="' + n.x + '" y="' + n.y + '" width="' + NODE_W + '" height="' + NODE_H + '" rx="2"/>' +
           '<g transform="translate(' + (n.x + 7) + ',' + (n.y + 7) + ')">' + chip(n.status) + "</g>";
      if (n.status !== "shipped") s += '<g transform="translate(' + (n.x + NODE_W - 19) + ',' + (n.y + 6) + ')">' + glyph(n.status) + "</g>";
      s += wrapName(n) +
           '<text class="sub" x="' + (n.x + 7) + '" y="' + (n.y + NODE_H - 6) + '">' + esc(n.seenLab) + "</text></g>";
    });

    s += "</svg>";
    canvas.innerHTML = s;
    head.innerHTML = '<svg class="graph" viewBox="0 0 ' + box.width + ' ' + HV + '" width="' + box.width +
                     '" height="' + HV + '" aria-hidden="true">' + hs + "</svg>";
    GW = box.width; GH = box.height;
    syncScale();
    canvas.firstChild.classList.toggle("flowing", injecting);
    wire();
    paintTree();
    tally();
  }

  /* the tree keeps every device and dims the ones the pane is not showing */
  function paintTree(){
    Array.prototype.forEach.call(document.querySelectorAll("#tree button[data-id]"), function(b){
      var n = BY_ID[b.dataset.id];
      b.classList.toggle("dim", !!n && !injecting && !passesFilter(n));
    });
  }

  /* --- the counts, in the status bar and in the prose ------------------- */
  var WORDS = ["nobody", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
               "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen",
               "nineteen", "twenty"];
  function say(n){ return WORDS[n] || String(n); }
  /* The prose count is authored inline so it reads correctly with scripting off
     and in the markdown twin, then recomputed here so editing a row cannot leave
     the paragraph asserting a stale number. */
  function tallyProse(c){
    var el = document.getElementById("tally-gaps");
    if (!el) return;
    var s = say(c.partial) + " device" + (c.partial === 1 ? "" : "s") + " carr" + (c.partial === 1 ? "ies" : "y") +
            " a yellow bang, " + say(c.frontier) + " ha" + (c.frontier === 1 ? "s" : "ve") + " no driver, " +
            say(c.passed) + " " + (c.passed === 1 ? "is" : "are") + " switched off, and " +
            say(c.phantom) + " " + (c.phantom === 1 ? "is" : "are") + " not present at all.";
    el.textContent = sentence(s);
  }
  function tally(){
    var c = { shipped: 0, partial: 0, frontier: 0, passed: 0, phantom: 0 };
    NODES.forEach(function(n){ c[n.status]++; });
    tallyProse(c);
    var shownCount = canvasList().length;
    var tail = injecting
      ? "injection flow: every untrusted read meets every privileged action in one buffer"
      : (selected ? BY_ID[selected].name + " · " + BY_ID[selected].seenLab
                  : (showHidden ? "select a device for its properties"
                                : c.phantom + " hidden. View > Show hidden devices"));
    document.getElementById("status").innerHTML =
      "<span>" + NODES.length + " devices</span>" +
      ORDER.map(function(k){ return "<span>" + c[k] + " " + esc(STATE[k][0]) + "</span>"; }).join("") +
      "<span>" + (filter === "all" ? "" : shownCount + " shown · ") + esc(tail) + "</span>";
  }

  /* --- tooltip. The shared hover engine (/hoist.js) owns when it shows, that
     it follows the cursor, the keyboard path, scroll, and bailing on touch, so a
     long-press on a phone can't fire it. This page owns only what it says. The
     plain /hoist.js specifier is what the build repoints at the hashed URL. ---- */
  var tip = document.getElementById("tip");
  var hoist = { hide: function(){} };
  function tipHtml(n){
    /* Every node shows an upside AND a downside, the way a skill-tree tooltip
       does. A shipped node carries an authored Costs clause; an unfinished one
       falls back to whatever is blocking it, so no device ever previews as pure
       upside. That was the actual defect in the first version of this page. */
    var con = n.costs || n.blocker;
    return '<span class="t">' + esc(n.name) + "</span>" +
      '<span class="st">' + esc(n.state) + " · " + esc(n.seenLab) + (n.approx ? " (year only)" : "") + "</span>" +
      '<span class="pro"><b>Buys:</b> ' + esc(n.why) + "</span>" +
      (con ? '<span class="con"><b>Costs:</b> ' + esc(sentence(con)) + "</span>" : "") +
      (n.costs && n.blocker ? '<span class="bl"><b>' + esc(n.blockerLabel) + ':</b> ' + esc(sentence(n.blocker)) + "</span>" : "") +
      (n.rivals.length ? '<span class="riv"><b>Competes with:</b> ' + esc(n.rivals.map(function(r){
        return BY_ID[r] ? BY_ID[r].name : r; }).join(", ")) + ". Points spent here are points not spent there.</span>" : "") +
      (n.bet ? '<span class="bet"><b>Bet' + (n.conf ? " (" + esc(n.conf) + " confidence)" : "") + ':</b> ' + esc(sentence(n.bet)) + "</span>" : "") +
      '<span class="x">' + esc(n.exText) + "</span>";
  }
  import("/hoist.js").then(function(m){
    hoist = m.createHoist({
      node: tip,
      findTarget: function(el){
        var g = el && el.closest ? el.closest(".dev") : null;
        return g && canvas.contains(g) ? g : null;
      },
      contentFor: function(g){ var n = BY_ID[g.dataset.id]; return n ? tipHtml(n) : ""; },
    });
  }).catch(function(){});
  function hideTip(){ hoist.hide(); }

  /* --- properties ------------------------------------------------------- */
  var dlg = document.getElementById("props");
  var TABS = [["tab-gen", "pane-gen"], ["tab-dep", "pane-dep"], ["tab-ex", "pane-ex"]];
  function branchName(k){
    for (var i = 0; i < BRANCHES.length; i++) if (BRANCHES[i][0] === k) return BRANCHES[i][1] + ", " + BRANCHES[i][2];
    return k;
  }
  function openProps(n){
    document.getElementById("props-title").textContent = n.name + " Properties";
    var st = STATE[n.status];
    document.getElementById("pane-gen").innerHTML =
      "<dl><dt>Device state</dt><dd><b>" + esc(st[0]) + "</b>. " + esc(st[1]) + "</dd>" +
      "<dt>Branch</dt><dd>" + esc(branchName(n.branch)) + "</dd>" +
      "<dt>Blast radius</dt><dd>" + esc(TIERS[n.tier].replace(/^\d+ · /, "")) + "</dd>" +
      "<dt>First seen</dt><dd>" + esc(n.seenLab) +
        (n.approx ? ' <span class="conf">(year established, month not)</span>' : "") + "</dd>" +
      "<dt>What it buys</dt><dd>" + esc(n.why) + "</dd>" +
      ((n.costs || n.blocker) ? "<dt>What it costs</dt><dd>" + esc(sentence(n.costs || n.blocker)) + "</dd>" : "") +
      (n.costs && n.blocker ? "<dt>" + esc(n.blockerLabel === "Passed over because" ? "Why it was passed over" : "What's in the way") +
        "</dt><dd>" + esc(sentence(n.blocker)) + "</dd>" : "") +
      (n.bet ? "<dt>Bet" + (n.conf ? ' <span class="conf">' + esc(n.conf) + " confidence</span>" : "") +
        '</dt><dd class="spec">' + esc(sentence(n.bet)) + "</dd>" : "") + "</dl>";

    var dependents = NODES.filter(function(o){ return o.deps.indexOf(n.id) > -1; });
    var chain = chainOf(n).map(function(id){ return BY_ID[id].name; });
    document.getElementById("pane-dep").innerHTML =
      "<dl><dt>This device needs</dt><dd>" + (n.deps.length ? esc(n.needs) : "nothing. It's a root.") + "</dd>" +
      "<dt>Full prerequisite chain</dt><dd>" +
      (chain.length ? esc(chain.join(" · ")) + ' <span class="conf">' + chain.length + " deep</span>"
                    : "none. This is where a branch starts.") + "</dd>" +
      (n.rivals.length ? "<dt>Competes with</dt><dd>" + esc(n.rivals.map(function(r){
        return BY_ID[r] ? BY_ID[r].name : r; }).join(", ")) +
        ". A zero-sum pick: investment in one of these is what stops the other being maintained.</dd>" : "") +
      "<dt>Depends on this device</dt><dd>" +
      (dependents.length ? dependents.map(function(o){ return esc(o.name); }).join(", ") : "nothing yet") + "</dd>" +
      (n.untrusted ? "<dt>Carries untrusted input</dt><dd>Yes. Whatever this reads reaches the context window as tokens, and the model cannot tell them from yours.</dd>" : "") +
      (n.authority ? "<dt>Privileged</dt><dd>Yes. An instruction that reaches the context window can be executed here.</dd>" : "") +
      "</dl>";

    document.getElementById("pane-ex").innerHTML =
      "<dl><dt>In the wild</dt><dd>" + esc(n.exText) + "</dd></dl>" +
      (n.links.length ? "<ul class='ex'>" + n.links.map(function(l){
        return "<li><a href='" + esc(l.href) + "'" + (/^https?:/.test(l.href) ? " rel='noopener external'" : "") +
               ">" + esc(l.text) + "</a></li>";
      }).join("") + "</ul>" : "");

    tab(0);
    if (dlg.showModal) dlg.showModal(); else dlg.setAttribute("open", "");
  }
  // The tab pattern: one Tab stop for the strip (roving tabindex), arrows and
  // Home/End to move along it, and a panel that takes focus itself when it
  // holds nothing focusable, so Tab from the strip lands on the text.
  // focusgroup would do the roving natively but isn't Baseline (2026-11-15).
  function tab(i){
    TABS.forEach(function(t, j){
      var b = document.getElementById(t[0]), pane = document.getElementById(t[1]);
      b.setAttribute("aria-selected", j === i ? "true" : "false");
      b.tabIndex = j === i ? 0 : -1;
      pane.hidden = j !== i;
      if (j === i && !pane.querySelector("a[href],button,input")) pane.tabIndex = 0;
      else pane.removeAttribute("tabindex");
    });
  }
  TABS.forEach(function(t, i){ document.getElementById(t[0]).addEventListener("click", function(){ tab(i); }); });
  document.querySelector("#props .tabs").addEventListener("keydown", function(e){
    var i = TABS.findIndex(function(t){ return t[0] === document.activeElement.id; });
    if (i < 0) return;
    var n = TABS.length, k = e.key;
    var next = k === "ArrowRight" ? (i + 1) % n : k === "ArrowLeft" ? (i - 1 + n) % n : k === "Home" ? 0 : k === "End" ? n - 1 : -1;
    if (next < 0) return;
    e.preventDefault();
    tab(next);
    document.getElementById(TABS[next][0]).focus();
  });
  /* --- the left tree ---------------------------------------------------- */
  function buildTree(){
    var ul = document.getElementById("tree"), html = "";
    BRANCHES.forEach(function(b){
      var kids = visible().filter(function(n){ return n.branch === b[0]; });
      html += '<li><details open><summary><span class="tw" aria-hidden="true"></span>' +
              '<span class="bn">' + esc(b[1]) + "</span></summary><ul>";
      kids.forEach(function(n){
        html += '<li><button type="button" data-id="' + esc(n.id) + '"><span class="tw"></span>' +
                '<svg class="gi" viewBox="0 0 13 13" aria-hidden="true">' + chip(n.status) + "</svg>" +
                '<span' + (n.status === "phantom" ? ' class="ph"' : "") + ">" + esc(n.name) + "</span></button></li>";
      });
      html += "</ul></details></li>";
    });
    ul.innerHTML = html;
  }
  document.getElementById("tree").addEventListener("click", function(ev){
    var btn = ev.target.closest("button[data-id]");
    if (btn) select(btn.dataset.id, true);
  });
  document.getElementById("tree").addEventListener("dblclick", function(ev){
    var btn = ev.target.closest("button[data-id]");
    if (btn) openProps(BY_ID[btn.dataset.id]);
  });

  function select(id, scroll){
    selected = id;
    draw();
    Array.prototype.forEach.call(document.querySelectorAll("#tree button[data-id]"), function(b){
      if (b.dataset.id === id) b.setAttribute("aria-current", "true");
      else b.removeAttribute("aria-current");
    });
    if (scroll) {
      var g = canvas.querySelector('.dev[data-id="' + id + '"]');
      if (g && g.scrollIntoView) g.scrollIntoView({ block: "center", inline: "nearest" });
    }
  }

  /* --- wiring ----------------------------------------------------------- */
  function wire(){
    Array.prototype.forEach.call(canvas.querySelectorAll(".dev"), function(g){
      var n = BY_ID[g.dataset.id];
      g.addEventListener("click", function(){ hideTip(); select(n.id, false); openProps(n); });
      g.addEventListener("keydown", function(ev){
        if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); select(n.id, false); openProps(n); }
      });
    });
  }

  function setMode(m){
    mode = m;
    document.getElementById("v-blast").setAttribute("aria-pressed", m === "blast" ? "true" : "false");
    document.getElementById("v-time").setAttribute("aria-pressed", m === "time" ? "true" : "false");
    draw();
  }
  document.getElementById("v-blast").addEventListener("click", function(){ setMode("blast"); });
  document.getElementById("v-time").addEventListener("click", function(){ setMode("time"); });

  var ZOOMS = { fit: "z-fit", fill: "z-fill", "100": "z-100" };
  function setZoom(z){
    zoom = z;
    Object.keys(ZOOMS).forEach(function(k){
      document.getElementById(ZOOMS[k]).setAttribute("aria-pressed", k === z ? "true" : "false");
    });
    /* fit is the one scale with nothing to scroll to, so it drops the reserved
       gutter as well as the overflow. Everything else keeps it, because a
       scrollbar that appears once the height is known would resize the board it
       just measured. */
    canvas.classList.toggle("z-fit", z === "fit");
    syncScale();
  }
  Object.keys(ZOOMS).forEach(function(k){
    document.getElementById(ZOOMS[k]).addEventListener("click", function(){ setZoom(k); });
  });
  /* Rotating a laptop into a projector, or Meet resizing a shared window, is a
     resize and nothing else: the layout is unchanged and only the display size
     of one SVG has to follow. */
  var rsz;
  window.addEventListener("resize", function(){
    clearTimeout(rsz);
    rsz = setTimeout(syncScale, 120);
  });
  document.getElementById("filter").addEventListener("change", function(ev){ filter = ev.target.value; draw(); });
  document.getElementById("inject").addEventListener("click", function(ev){
    injecting = !injecting;
    ev.currentTarget.setAttribute("aria-pressed", injecting ? "true" : "false");
    draw();
  });
  document.getElementById("tradeoff").addEventListener("click", function(ev){
    tradeoffs = !tradeoffs;
    ev.currentTarget.setAttribute("aria-pressed", tradeoffs ? "true" : "false");
    draw();
  });

  /* the View menu, the one real dropdown, and the reveal for the speculative tier.
     It is a popover="auto", the way nav-tray.js's balloon and notepad.js's menus
     are, so light dismiss, Esc and the top layer are the platform's and the
     document click listener is gone. The markup keeps `hidden`, so an engine
     without the Popover API falls back to toggling it.
     Two things stay ours. Esc and a picked item move focus back to View BEFORE
     the popover hides: left to the platform, the hide restores focus
     mid-operation, and a focusin that asks an infotip to showPopover then throws
     InvalidStateError in Chrome 152 (#1032 met it on the tray). And a press on
     View while the menu is open light-dismisses it before the click lands where
     showPopover's `source` is unsupported, so the press is remembered and that
     click closes instead of reopening. A keydown on View forgets it, since a
     press dragged off View never clicks and would leave the next Enter closing
     a closed menu (the rule nav-tray.js and notepad.js share). */
  var viewBtn = document.getElementById("m-view"), viewMenu = document.getElementById("view-menu"),
      hiddenItem = document.getElementById("m-hidden");
  var HAS_POPOVER = "showPopover" in HTMLElement.prototype, pressedOpen = false;
  function menuOpen(){ return HAS_POPOVER ? viewMenu.matches(":popover-open") : !viewMenu.hidden; }
  if (HAS_POPOVER) {
    viewMenu.hidden = false;
    viewMenu.popover = "auto";
    viewMenu.addEventListener("beforetoggle", function(ev){
      viewBtn.setAttribute("aria-expanded", ev.newState === "open" ? "true" : "false");
    });
    viewBtn.addEventListener("pointerdown", function(){ pressedOpen = menuOpen(); });
    viewBtn.addEventListener("keydown", function(){ pressedOpen = false; });
  }
  function openMenu(open, restore){
    if (open) {
      var r = viewBtn.getBoundingClientRect();
      viewMenu.style.left = r.left + "px";
      viewMenu.style.top = r.bottom + "px";
    } else if (restore) viewBtn.focus();
    if (!HAS_POPOVER) {
      viewMenu.hidden = !open;
      viewBtn.setAttribute("aria-expanded", open ? "true" : "false");
    } else if (open) viewMenu.showPopover({ source: viewBtn });
    else if (menuOpen()) viewMenu.hidePopover();
  }
  // The menu keyboard model photos-view.js and notepad.js follow: a keyboard
  // open (Enter/Space, or ArrowDown/ArrowUp on View) lands on an item, the
  // arrows and Home/End move inside, and Escape or Tab hands focus back to View.
  var menuItems = [hiddenItem, document.getElementById("m-tree")];
  viewBtn.addEventListener("click", function(ev){
    ev.stopPropagation();
    var wasOpen = pressedOpen || menuOpen();
    pressedOpen = false;
    openMenu(!wasOpen);
    if (!wasOpen && ev.detail === 0) menuItems[0].focus();
  });
  viewBtn.addEventListener("keydown", function(ev){
    if (ev.key !== "ArrowDown" && ev.key !== "ArrowUp") return;
    ev.preventDefault();
    if (!menuOpen()) openMenu(true);
    menuItems[ev.key === "ArrowUp" ? menuItems.length - 1 : 0].focus();
  });
  viewMenu.addEventListener("keydown", function(ev){
    var k = ev.key, at = menuItems.indexOf(document.activeElement), n = menuItems.length, to = -1;
    if (k === "Escape" || k === "Tab") {
      // Tab is not prevented: focus returns to View first, then Tab moves on from there.
      if (k === "Escape") ev.preventDefault();
      openMenu(false, true);
      return;
    }
    if (k === "ArrowDown" || k === "ArrowUp") to = (at + (k === "ArrowDown" ? 1 : -1) + n) % n;
    else if (k === "Home" || k === "End") to = k === "Home" ? 0 : n - 1;
    if (to < 0) return;
    ev.preventDefault();
    menuItems[to].focus();
  });
  var treeItem = document.getElementById("m-tree");
  function setTree(on){
    treeItem.setAttribute("aria-checked", on ? "true" : "false");
    treeItem.querySelector(".tick").textContent = on ? "✓" : "";
    document.querySelector(".mmc").classList.toggle("no-tree", !on);
    syncScale();
  }
  treeItem.addEventListener("click", function(){
    setTree(treeItem.getAttribute("aria-checked") !== "true");
    openMenu(false, true);
  });
  hiddenItem.addEventListener("click", function(){
    setHidden(!showHidden);
    openMenu(false, true);
  });
  function setHidden(on){
    showHidden = on;
    hiddenItem.setAttribute("aria-checked", on ? "true" : "false");
    hiddenItem.querySelector(".tick").textContent = on ? "✓" : "";
    buildTree();
    if (!on && selected && BY_ID[selected].status === "phantom") selected = null;
    draw();
  }
  // Without popover there is no light dismiss, so an outside press and Esc
  // anywhere still close the fallback menu.
  if (!HAS_POPOVER) {
    document.addEventListener("click", function(ev){
      if (!viewMenu.hidden && !viewMenu.contains(ev.target) && ev.target !== viewBtn) openMenu(false);
    });
    document.addEventListener("keydown", function(ev){
      if (ev.key === "Escape" && !viewMenu.hidden) openMenu(false, true);
    });
  }

  document.getElementById("reset").addEventListener("click", function(){
    filter = "all"; injecting = false; selected = null; tradeoffs = true;
    document.getElementById("filter").value = "all";
    document.getElementById("inject").setAttribute("aria-pressed", "false");
    document.getElementById("tradeoff").setAttribute("aria-pressed", "true");
    setHidden(false);
    setTree(true);
    setZoom("fill");
    setMode("blast");
  });

  buildTree();
  draw();
})();
