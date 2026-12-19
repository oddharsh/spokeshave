
/* /access — the graph is a VIEW over the table in this document, never a second
   copy of it. Parsing the DOM rather than shipping a JSON twin means the flat
   table is the only source: it feeds the markdown twin, it survives with
   scripting off, and a node cannot drift between the two representations. */
(() => {
  const $ = (id) => document.getElementById(id);
  const table = $("devs");
  if (!table) return;

  const BRANCHES = [
    ["perception", "Perception", "getting the world in"],
    ["declared", "Declared surfaces", "what the world says about itself"],
    ["cognition", "Cognition", "thinking about it"],
    ["manipulation", "Manipulation", "acting on things"],
    ["feedback", "Feedback", "learning what happened"],
    ["expression", "Expression", "handing it back"],
    ["authority", "Authority", "being allowed to"],
  ];
  const TIERS = [
    "0 · reads what it's handed",
    "1 · reads the world",
    "2 · changes its own machine",
    "3 · changes someone else's",
    "4 · spends",
    "5 · moves atoms",
  ];
  const STATE = {
    shipped: ["installed", "the driver is loaded and something depends on it"],
    partial: ["yellow bang", "it works, and it works badly enough to matter"],
    frontier: ["unknown device", "present on the bus, no driver installed"],
    passed: ["disabled", "built, and then the ecosystem switched it off"],
    phantom: ["not present", "describable, attached to nothing. speculative"],
  };
  const ORDER = ["shipped", "partial", "frontier", "passed", "phantom"];
  const ORIGIN_Y = 2022, ORIGIN_M = 11, NOW = 45;

  const monthIndex = (seen) => {
    const m = /^(\d{4})(?:-(\d{2}))?$/.exec(seen || "");
    return m ? (+m[1] - ORIGIN_Y) * 12 + ((m[2] ? +m[2] : 7) - ORIGIN_M) : null;
  };
  const splitList = (v) => (v ? v.split(",") : []);

  const NODES = [], BY_ID = {};
  for (const tb of table.tBodies) {
    const tbBranch = tb.dataset.branch || "";
    for (const tr of tb.rows) {
      const c = tr.cells, d = tr.dataset, flags = splitList(d.flags);
      const n = {
        id: d.id,
        name: c[0].textContent.trim(),
        branch: d.branch || tbBranch,
        tier: +d.tier,
        seen: d.seen || "",
        month: monthIndex(d.seen),
        approx: /^\d{4}$/.test(d.seen || ""),
        status: d.status,
        state: c[1].textContent.trim(),
        seenLab: c[3].textContent.trim(),
        deps: splitList(d.deps),
        rivals: splitList(d.rivals),
        needs: c[4].textContent.trim(),
        why: c[5].textContent.trim(),
        exText: c[6].textContent.trim(),
        conf: d.confidence || "",
        links: [...c[6].querySelectorAll("a")].map((a) => ({ text: a.textContent, href: a.getAttribute("href") })),
        untrusted: flags.includes("untrusted"),
        authority: flags.includes("authority"),
        junction: flags.includes("junction"),
      };
      for (const label of ["Costs:", "Bet:", "Passed over because:", "In the way:"]) {
        const cut = n.why.indexOf(label);
        if (cut < 0) continue;
        const key = label === "Bet:" ? "bet" : label === "Costs:" ? "costs" : "blocker";
        n[key] = n.why.slice(cut + label.length).trim();
        if (key === "blocker") n.blockerLabel = label.slice(0, -1);
        n.why = n.why.slice(0, cut).trim();
      }
      if (n.status === "phantom") tr.classList.add("ph");
      NODES.push(n);
      BY_ID[n.id] = n;
    }
  }

  for (const n of NODES) {
    for (const r of n.rivals) {
      const o = BY_ID[r];
      if (o && !o.rivals.includes(n.id)) o.rivals.push(n.id);
    }
  }
  const RIVALRIES = [];
  for (const n of NODES) for (const r of n.rivals) if (n.id < r) RIVALRIES.push([n.id, r]);

  const chainOf = (n, seen = {}) => {
    for (const d of n.deps) {
      if (seen[d] || !BY_ID[d]) continue;
      seen[d] = true;
      chainOf(BY_ID[d], seen);
    }
    return Object.keys(seen);
  };

  let mode = "blast", filter = "all", injecting = false, selected = null, showHidden = false, tradeoffs = true, zoom = "fill";
  let GW = 0, GH = 0, HV = 0;
  const visible = () => NODES.filter((n) => showHidden || n.status !== "phantom");
  const passesFilter = (n) => filter === "all" || (filter === "gaps" ? n.status !== "shipped" : n.status === filter);
  const canvasList = () => (injecting ? visible() : visible().filter(passesFilter));

  const COL_W = 142, NODE_W = 132, NODE_H = 40, ROW_H = 52, HEAD_H = 26, BAND_HEAD = 15, BAND_PAD = 6, LEFT = 4;
  const PRE_X = 4, PRE_W = 156, GAP = 16, AXIS_W = 648, SPEC_GAP = 18, SPEC_W = 156, LANE_HEAD = 14;

  const blastLayout = (list) => {
    const bands = [];
    let y = HEAD_H;
    TIERS.forEach((label, tier) => {
      const stacks = BRANCHES.map((b) => list.filter((n) => n.tier === tier && n.branch === b[0]));
      const tall = Math.max(0, ...stacks.map((s) => s.length));
      if (!tall) return;
      stacks.forEach((stack, bi) => {
        stack.forEach((n, i) => {
          n.x = LEFT + bi * COL_W + (COL_W - NODE_W) / 2;
          n.y = y + BAND_HEAD + i * ROW_H;
        });
      });
      const h = tall * ROW_H + BAND_HEAD + BAND_PAD;
      bands.push({ label, y, h, alt: tier % 2 === 1 });
      y += h;
    });
    return { kind: "blast", bands, width: LEFT * 2 + BRANCHES.length * COL_W, height: y + 6 };
  };

  const timeLayout = (list) => {
    const axisX = PRE_X + PRE_W + GAP, specX = axisX + AXIS_W + SPEC_GAP, span = AXIS_W - NODE_W;
    const lanes = [];
    let y = 36;
    for (const b of BRANCHES) {
      const mine = list.filter((n) => n.branch === b[0]);
      for (const n of mine) {
        n.x = n.month === null
          ? specX + (SPEC_W - NODE_W) / 2
          : n.month < 0
            ? PRE_X + (PRE_W - NODE_W) / 2
            : axisX + Math.max(0, Math.min(1, n.month / NOW)) * span;
      }
      mine.sort((a, c) => a.x - c.x);
      const ends = [];
      for (const n of mine) {
        let r = 0;
        while (ends[r] !== undefined && ends[r] > n.x - 6) r++;
        ends[r] = n.x + NODE_W;
        n.y = y + LANE_HEAD + r * ROW_H;
      }
      const h = Math.max(1, ends.length) * ROW_H + LANE_HEAD + 6;
      lanes.push({ label: b[1], y, h });
      y += h;
    }
    return { kind: "time", lanes, axisX, specX, span, width: specX + SPEC_W + 4, height: y + 6 };
  };

  const ESC = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
  const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ESC[c]);
  const sentence = (s) => (s ? s[0].toUpperCase() + s.slice(1) : s);
  const curve = (a, b) => {
    const x1 = a.x + NODE_W / 2, y1 = a.y + NODE_H / 2, x2 = b.x + NODE_W / 2, y2 = b.y + NODE_H / 2, m = (y1 + y2) / 2;
    return `M${x1} ${y1}C${x1} ${m} ${x2} ${m} ${x2} ${y2}`;
  };
  const GLYPHS = {
    partial: '<g class="gl gw"><path d="M6 0 12 10H0Z"/><rect x="5.3" y="3.4" width="1.4" height="3.7"/><rect x="5.3" y="7.7" width="1.4" height="1.4"/></g>',
    frontier: '<g class="gl mc"><circle cx="6" cy="6" r="5.6"/><text x="6" y="9.3" text-anchor="middle">?</text></g>',
    passed: '<g class="gl xt"><path d="M1.6 1.6 10.4 10.4M10.4 1.6 1.6 10.4"/></g>',
    phantom: '<g class="gl w7"><circle cx="6" cy="6" r="5.4"/></g>',
  };
  const chip = (st) =>
    `<g class="s-${st}"><rect class="chip" x="0" y="1.5" width="13" height="10" rx="1"/><rect class="eu" x="2.6" y="4" width="7.8" height="5.5"/><path class="chip" d="M3 0h1.2v1.6H3zm5.8 0H10v1.6H8.8zM3 11.4h1.2V13H3zm5.8 0H10V13H8.8z"/></g>`;

  const wrapName = (n) => {
    const lines = [""];
    for (const w of n.name.split(" ")) {
      const probe = lines[lines.length - 1] ? lines[lines.length - 1] + " " + w : w;
      if (probe.length > 19 && lines.length < 2) lines.push(w);
      else lines[lines.length - 1] = probe;
    }
    return lines.map((t, i) => `<text class="nm" x="${n.x + 22}" y="${n.y + 15 + i * 11}">${esc(t)}</text>`).join("");
  };

  const canvas = $("canvas"), head = $("colhead"), board = canvas.parentNode;
  const split = document.querySelector(".nq"),
    pane = document.querySelector(".window>.content"),
    statusBar = $("status"),
    legend = document.querySelector(".hk");

  const fitSplit = () => {
    if (!split || !pane) return;
    const top = split.getBoundingClientRect().top - pane.getBoundingClientRect().top + pane.scrollTop;
    const reserve = (statusBar ? statusBar.offsetHeight : 22) + (legend ? legend.offsetHeight : 16) + 20;
    split.style.height = Math.max(300, Math.min(1180, Math.round(pane.clientHeight - top - reserve))) + "px";
  };

  const syncScale = () => {
    const g = canvas.querySelector("svg.graph"), h = head.firstChild;
    if (!g || !GW) return;
    fitSplit();
    const rawW = zoom === "fit" ? Math.min(canvas.clientWidth, (board.clientHeight * GW) / (GH + HV)) : zoom === "100" ? GW : canvas.clientWidth;
    const w = Math.max(160, Math.round(rawW));
    g.setAttribute("width", w);
    g.setAttribute("height", Math.round((w * GH) / GW));
    if (h) {
      h.setAttribute("width", w);
      h.setAttribute("height", Math.round((w * HV) / GW));
    }
  };

  const draw = () => {
    const list = canvasList();
    const box = mode === "time" ? timeLayout(list) : blastLayout(list);
    let hs = "";
    let s =
      `<svg class="graph" viewBox="0 0 ${box.width} ${box.height}" width="${box.width}" height="${box.height}" role="img" aria-label="Dependency graph of ${list.length} flavors of model access, arranged by ${mode === "time" ? "date" : "blast radius"}"><defs><marker id="rv" viewBox="0 0 6 6" refX="3" refY="3" markerWidth="5" markerHeight="5" orient="auto"><circle cx="3" cy="3" r="2.4" fill="#b8860b"/></marker></defs>`;

    if (box.kind === "blast") {
      for (const b of box.bands) {
        s += `<g class="band${b.alt ? " alt" : ""}"><rect x="0" y="${b.y}" width="${box.width}" height="${b.h}"/><text x="6" y="${b.y + 11}">${esc(b.label)}</text></g><line class="bandline" x1="0" y1="${b.y}" x2="${box.width}" y2="${b.y}"/>`;
      }
      HV = HEAD_H;
      hs = `<g class="ur">${BRANCHES.map((b, i) => `<text x="${LEFT + i * COL_W + COL_W / 2}" y="17" text-anchor="middle">${esc(b[1])}</text>`).join("")}</g>`;
    } else {
      const ax = box.axisX, sp = box.span, bx = PRE_X + PRE_W + GAP / 2, nx = ax + sp;
      HV = 34;
      s += `<g class="region"><rect x="${PRE_X}" y="30" width="${PRE_W}" height="${box.height - 34}"/></g><g class="region spec"><rect x="${box.specX}" y="30" width="${SPEC_W}" height="${box.height - 34}"/></g><g class="axis">`;
      hs = `<g class="region"><text x="${PRE_X + 3}" y="30">before 2022</text></g><g class="region spec"><text x="${box.specX + 3}" y="30">not yet · speculative</text></g><path class="ol" d="M${bx - 3} 34 l6 -9M${bx + 1} 34 l6 -9"/><g class="axis"><line x1="${ax}" y1="33" x2="${ax + AXIS_W}" y2="33"/>`;
      for (let yr = 2023; yr <= 2026; yr++) {
        const tx = ax + (((yr - ORIGIN_Y) * 12 + (1 - ORIGIN_M)) / NOW) * sp;
        s += `<line x1="${tx}" y1="0" x2="${tx}" y2="${box.height - 4}" stroke="#e0e4ee"/>`;
        hs += `<text x="${tx + 3}" y="30">${yr}</text>`;
      }
      s += `</g><line class="km" x1="${nx}" y1="0" x2="${nx}" y2="${box.height - 4}"/><text class="wl" x="${nx - 20}" y="${box.height - 6}">now</text><g class="lane">`;
      hs += `<text x="${ax}" y="17">Nov 2022</text></g><line class="km" x1="${nx}" y1="20" x2="${nx}" y2="34"/>`;
      for (const l of box.lanes) {
        s += `<line class="bandline" x1="0" y1="${l.y}" x2="${box.width}" y2="${l.y}"/><text x="6" y="${l.y + 10}">${esc(l.label)}</text>`;
      }
      s += "</g>";
    }

    const shown = new Set(list.map((n) => n.id));
    for (const n of list) {
      for (const d of n.deps) {
        const p = BY_ID[d];
        if (!p || !shown.has(d)) continue;
        s += `<path class="edge${selected && (selected === n.id || selected === d) ? " lit" : ""}" d="${curve(p, n)}"/>`;
      }
    }
    if (tradeoffs) {
      for (const [a, b] of RIVALRIES) {
        if (shown.has(a) && shown.has(b)) s += `<path class="rival" d="${curve(BY_ID[a], BY_ID[b])}" marker-start="url(#rv)" marker-end="url(#rv)"/>`;
      }
    }
    const hub = BY_ID.ctx;
    if (hub && shown.has("ctx")) {
      for (const n of list) {
        if (n.untrusted && n !== hub) s += `<path class="flow" d="${curve(n, hub)}"/>`;
        if (n.authority) s += `<path class="flow" d="${curve(hub, n)}"/>`;
      }
    }
    for (const n of list) {
      const cls = `dev st-${n.status}${selected === n.id ? " sel" : ""}${injecting && n.junction ? " junction" : ""}`;
      const label = `${n.name}. ${n.state}, ${n.seenLab}${n.blocker ? ". In the way: " + n.blocker : ""}${n.bet ? ". Bet: " + n.bet : ""}`;
      s += `<g class="${cls}" data-id="${esc(n.id)}" tabindex="0" role="button" aria-label="${esc(label)}"><rect class="box" x="${n.x}" y="${n.y}" width="${NODE_W}" height="${NODE_H}" rx="2"/><g transform="translate(${n.x + 7},${n.y + 7})">${chip(n.status)}</g>${GLYPHS[n.status] ? `<g transform="translate(${n.x + NODE_W - 19},${n.y + 6})">${GLYPHS[n.status]}</g>` : ""}${wrapName(n)}<text class="sub" x="${n.x + 7}" y="${n.y + NODE_H - 6}">${esc(n.seenLab)}</text></g>`;
    }
    canvas.innerHTML = s + "</svg>";
    head.innerHTML = `<svg class="graph" viewBox="0 0 ${box.width} ${HV}" width="${box.width}" height="${HV}" aria-hidden="true">${hs}</svg>`;
    GW = box.width;
    GH = box.height;
    syncScale();
    canvas.firstChild.classList.toggle("flowing", injecting);
    paintTree();
    tally();
  };

  const paintTree = () => {
    for (const b of document.querySelectorAll("#tree button[data-id]")) {
      const n = BY_ID[b.dataset.id];
      b.classList.toggle("dim", !!n && !injecting && !passesFilter(n));
    }
  };

  const WORDS = "nobody one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty".split(" ");
  const say = (n) => WORDS[n] || String(n);
  const tally = () => {
    const c = { shipped: 0, partial: 0, frontier: 0, passed: 0, phantom: 0 };
    for (const n of NODES) c[n.status]++;
    const el = $("tally-gaps");
    if (el) {
      el.textContent = sentence(
        `${say(c.partial)} device${c.partial === 1 ? "" : "s"} carr${c.partial === 1 ? "ies" : "y"} a yellow bang, ${say(c.frontier)} ha${c.frontier === 1 ? "s" : "ve"} no driver, ${say(c.passed)} ${c.passed === 1 ? "is" : "are"} switched off, and ${say(c.phantom)} ${c.phantom === 1 ? "is" : "are"} not present at all.`,
      );
    }
    const tail = injecting
      ? "injection flow: every untrusted read meets every privileged action in one buffer"
      : selected
        ? `${BY_ID[selected].name} · ${BY_ID[selected].seenLab}`
        : showHidden
          ? "select a device for its properties"
          : `${c.phantom} hidden. View > Show hidden devices`;
    statusBar.innerHTML =
      `<span>${NODES.length} devices</span>` +
      ORDER.map((k) => `<span>${c[k]} ${esc(STATE[k][0])}</span>`).join("") +
      `<span>${filter === "all" ? "" : `${canvasList().length} shown · `}${esc(tail)}</span>`;
  };

  const tip = $("tip");
  let hoist = { hide() {} };
  const rivalNames = (n) => n.rivals.map((r) => (BY_ID[r] ? BY_ID[r].name : r)).join(", ");
  const tipHtml = (n) => {
    const con = n.costs || n.blocker;
    return (
      `<span class="t">${esc(n.name)}</span><span class="st">${esc(n.state)} · ${esc(n.seenLab)}${n.approx ? " (year only)" : ""}</span><span class="pro"><b>Buys:</b> ${esc(n.why)}</span>` +
      (con ? `<span class="x4"><b>Costs:</b> ${esc(sentence(con))}</span>` : "") +
      (n.costs && n.blocker ? `<span class="bl"><b>${esc(n.blockerLabel)}:</b> ${esc(sentence(n.blocker))}</span>` : "") +
      (n.rivals.length ? `<span class="riv"><b>Competes with:</b> ${esc(rivalNames(n))}. Points spent here are points not spent there.</span>` : "") +
      (n.bet ? `<span class="bet"><b>Bet${n.conf ? ` (${esc(n.conf)} confidence)` : ""}:</b> ${esc(sentence(n.bet))}</span>` : "") +
      `<span class="x">${esc(n.exText)}</span>`
    );
  };
  import("/a/hoist.2bef205a.js")
    .then((m) => {
      hoist = m.createHoist({
        node: tip,
        findTarget: (el) => {
          const g = el && el.closest ? el.closest(".dev") : null;
          return g && canvas.contains(g) ? g : null;
        },
        contentFor: (g) => {
          const n = BY_ID[g.dataset.id];
          return n ? tipHtml(n) : "";
        },
      });
    })
    .catch(() => {});

  const dlg = $("props");
  const TABS = [["tab-gen", "pane-gen"], ["tab-dep", "pane-dep"], ["tab-ex", "pane-ex"]];
  const dlRow = (k, v, cls) => `<dt>${k}</dt><dd${cls ? ` class="${cls}"` : ""}>${v}</dd>`;
  const openProps = (n) => {
    $("props-title").textContent = n.name + " Properties";
    const st = STATE[n.status];
    const b = BRANCHES.find((x) => x[0] === n.branch);
    const con = n.costs || n.blocker;
    $("pane-gen").innerHTML =
      "<dl>" +
      dlRow("Device state", `<b>${esc(st[0])}</b>. ${esc(st[1])}`) +
      dlRow("Branch", esc(b ? `${b[1]}, ${b[2]}` : n.branch)) +
      dlRow("Blast radius", esc(TIERS[n.tier].replace(/^\d+ · /, ""))) +
      dlRow("First seen", esc(n.seenLab) + (n.approx ? ' <span class="ay">(year established, month not)</span>' : "")) +
      dlRow("What it buys", esc(n.why)) +
      (con ? dlRow("What it costs", esc(sentence(con))) : "") +
      (n.costs && n.blocker ? dlRow(esc(n.blockerLabel === "Passed over because" ? "Why it was passed over" : "What's in the way"), esc(sentence(n.blocker))) : "") +
      (n.bet ? dlRow(`Bet${n.conf ? ` <span class="ay">${esc(n.conf)} confidence</span>` : ""}`, esc(sentence(n.bet)), "spec") : "") +
      "</dl>";

    const dependents = NODES.filter((o) => o.deps.includes(n.id));
    const chain = chainOf(n).map((id) => BY_ID[id].name);
    $("pane-dep").innerHTML =
      "<dl>" +
      dlRow("This device needs", n.deps.length ? esc(n.needs) : "nothing. It's a root.") +
      dlRow("Full prerequisite chain", chain.length ? `${esc(chain.join(" · "))} <span class="ay">${chain.length} deep</span>` : "none. This is where a branch starts.") +
      (n.rivals.length ? dlRow("Competes with", `${esc(rivalNames(n))}. A zero-sum pick: investment in one of these is what stops the other being maintained.`) : "") +
      dlRow("Depends on this device", dependents.length ? dependents.map((o) => esc(o.name)).join(", ") : "nothing yet") +
      (n.untrusted ? dlRow("Carries untrusted input", "Yes. Whatever this reads reaches the context window as tokens, and the model cannot tell them from yours.") : "") +
      (n.authority ? dlRow("Privileged", "Yes. An instruction that reaches the context window can be executed here.") : "") +
      "</dl>";

    $("pane-ex").innerHTML =
      `<dl>${dlRow("In the wild", esc(n.exText))}</dl>` +
      (n.links.length
        ? `<ul class="ex">${n.links.map((l) => `<li><a href="${esc(l.href)}"${/^https?:/.test(l.href) ? ' rel="noopener external"' : ""}>${esc(l.text)}</a></li>`).join("")}</ul>`
        : "");

    tab(0);
    if (dlg.showModal) dlg.showModal();
    else dlg.setAttribute("open", "");
  };

  const tab = (i) => {
    TABS.forEach(([bid, pid], j) => {
      const b = $(bid), p = $(pid);
      b.setAttribute("aria-selected", String(j === i));
      b.tabIndex = j === i ? 0 : -1;
      p.hidden = j !== i;
      if (j === i && !p.querySelector("a[href],button,input")) p.tabIndex = 0;
      else p.removeAttribute("tabindex");
    });
  };
  TABS.forEach(([bid], i) => $(bid).addEventListener("click", () => tab(i)));
  document.querySelector("#props .tabs").addEventListener("keydown", (e) => {
    const i = TABS.findIndex(([bid]) => bid === document.activeElement.id);
    if (i < 0) return;
    const n = TABS.length, k = e.key;
    const next = k === "ArrowRight" ? (i + 1) % n : k === "ArrowLeft" ? (i - 1 + n) % n : k === "Home" ? 0 : k === "End" ? n - 1 : -1;
    if (next < 0) return;
    e.preventDefault();
    tab(next);
    $(TABS[next][0]).focus();
  });

  const tree = $("tree");
  const buildTree = () => {
    const vis = visible();
    tree.innerHTML = BRANCHES.map(([key, label]) => {
      const kids = vis
        .filter((n) => n.branch === key)
        .map(
          (n) =>
            `<li><button type="button" data-id="${esc(n.id)}"><span class="tw"></span><svg class="gi" viewBox="0 0 13 13" aria-hidden="true">${chip(n.status)}</svg><span${n.status === "phantom" ? ' class="ph"' : ""}>${esc(n.name)}</span></button></li>`,
        )
        .join("");
      return `<li><details open><summary><span class="tw" aria-hidden="true"></span><span class="bn">${esc(label)}</span></summary><ul>${kids}</ul></details></li>`;
    }).join("");
  };
  tree.addEventListener("click", (ev) => {
    const btn = ev.target.closest("button[data-id]");
    if (btn) select(btn.dataset.id, true);
  });
  tree.addEventListener("dblclick", (ev) => {
    const btn = ev.target.closest("button[data-id]");
    if (btn) openProps(BY_ID[btn.dataset.id]);
  });

  const select = (id, scroll) => {
    selected = id;
    draw();
    for (const b of document.querySelectorAll("#tree button[data-id]")) {
      if (b.dataset.id === id) b.setAttribute("aria-current", "true");
      else b.removeAttribute("aria-current");
    }
    if (scroll) {
      const g = canvas.querySelector(`.dev[data-id="${id}"]`);
      if (g && g.scrollIntoView) g.scrollIntoView({ block: "center", inline: "nearest" });
    }
  };

  canvas.addEventListener("click", (ev) => {
    const g = ev.target.closest(".dev");
    if (!g) return;
    hoist.hide();
    select(g.dataset.id, false);
    openProps(BY_ID[g.dataset.id]);
  });
  canvas.addEventListener("keydown", (ev) => {
    if (ev.key !== "Enter" && ev.key !== " ") return;
    const g = ev.target.closest(".dev");
    if (!g) return;
    ev.preventDefault();
    select(g.dataset.id, false);
    openProps(BY_ID[g.dataset.id]);
  });

  const setMode = (m) => {
    mode = m;
    $("v-blast").setAttribute("aria-pressed", String(m === "blast"));
    $("v-time").setAttribute("aria-pressed", String(m === "time"));
    draw();
  };
  $("v-blast").addEventListener("click", () => setMode("blast"));
  $("v-time").addEventListener("click", () => setMode("time"));

  const ZOOMS = { fit: "z-fit", fill: "z-fill", "100": "z-100" };
  const setZoom = (z) => {
    zoom = z;
    for (const [k, id] of Object.entries(ZOOMS)) $(id).setAttribute("aria-pressed", String(k === z));
    canvas.classList.toggle("e9d", z === "fit");
    syncScale();
  };
  for (const [k, id] of Object.entries(ZOOMS)) $(id).addEventListener("click", () => setZoom(k));

  let rsz;
  addEventListener("resize", () => {
    clearTimeout(rsz);
    rsz = setTimeout(syncScale, 120);
  });
  $("filter").addEventListener("change", (ev) => {
    filter = ev.target.value;
    draw();
  });
  $("inject").addEventListener("click", (ev) => {
    injecting = !injecting;
    ev.currentTarget.setAttribute("aria-pressed", String(injecting));
    draw();
  });
  $("tradeoff").addEventListener("click", (ev) => {
    tradeoffs = !tradeoffs;
    ev.currentTarget.setAttribute("aria-pressed", String(tradeoffs));
    draw();
  });

  const viewBtn = $("m-view"), viewMenu = $("view-menu"), hiddenItem = $("m-hidden"), treeItem = $("m-tree");
  const HAS_POPOVER = "showPopover" in HTMLElement.prototype;
  let pressedOpen = false;
  const menuOpen = () => (HAS_POPOVER ? viewMenu.matches(":popover-open") : !viewMenu.hidden);
  if (HAS_POPOVER) {
    viewMenu.hidden = false;
    viewMenu.popover = "auto";
    viewMenu.addEventListener("beforetoggle", (ev) => viewBtn.setAttribute("aria-expanded", String(ev.newState === "open")));
    viewBtn.addEventListener("pointerdown", () => { pressedOpen = menuOpen(); });
    viewBtn.addEventListener("keydown", () => { pressedOpen = false; });
  }
  const openMenu = (open, restore) => {
    if (open) {
      const r = viewBtn.getBoundingClientRect();
      viewMenu.style.left = r.left + "px";
      viewMenu.style.top = r.bottom + "px";
    } else if (restore) viewBtn.focus();
    if (!HAS_POPOVER) {
      viewMenu.hidden = !open;
      viewBtn.setAttribute("aria-expanded", String(open));
    } else if (open) viewMenu.showPopover({ source: viewBtn });
    else if (menuOpen()) viewMenu.hidePopover();
  };
  const menuItems = [hiddenItem, treeItem];
  viewBtn.addEventListener("click", (ev) => {
    ev.stopPropagation();
    const wasOpen = pressedOpen || menuOpen();
    pressedOpen = false;
    openMenu(!wasOpen);
    if (!wasOpen && ev.detail === 0) menuItems[0].focus();
  });
  viewBtn.addEventListener("keydown", (ev) => {
    if (ev.key !== "ArrowDown" && ev.key !== "ArrowUp") return;
    ev.preventDefault();
    if (!menuOpen()) openMenu(true);
    menuItems[ev.key === "ArrowUp" ? menuItems.length - 1 : 0].focus();
  });
  viewMenu.addEventListener("keydown", (ev) => {
    const k = ev.key, at = menuItems.indexOf(document.activeElement), n = menuItems.length;
    if (k === "Escape" || k === "Tab") {
      if (k === "Escape") ev.preventDefault();
      openMenu(false, true);
      return;
    }
    const to = k === "ArrowDown" ? (at + 1) % n : k === "ArrowUp" ? (at - 1 + n) % n : k === "Home" ? 0 : k === "End" ? n - 1 : -1;
    if (to < 0) return;
    ev.preventDefault();
    menuItems[to].focus();
  });
  const setTree = (on) => {
    treeItem.setAttribute("aria-checked", String(on));
    treeItem.querySelector(".tick").textContent = on ? "✓" : "";
    document.querySelector(".tq").classList.toggle("ro", !on);
    syncScale();
  };
  const setHidden = (on) => {
    showHidden = on;
    hiddenItem.setAttribute("aria-checked", String(on));
    hiddenItem.querySelector(".tick").textContent = on ? "✓" : "";
    buildTree();
    if (!on && selected && BY_ID[selected].status === "phantom") selected = null;
    draw();
  };
  treeItem.addEventListener("click", () => { setTree(treeItem.getAttribute("aria-checked") !== "true"); openMenu(false, true); });
  hiddenItem.addEventListener("click", () => { setHidden(!showHidden); openMenu(false, true); });
  if (!HAS_POPOVER) {
    document.addEventListener("click", (ev) => { if (!viewMenu.hidden && !viewMenu.contains(ev.target) && ev.target !== viewBtn) openMenu(false); });
    document.addEventListener("keydown", (ev) => { if (ev.key === "Escape" && !viewMenu.hidden) openMenu(false, true); });
  }
  $("reset").addEventListener("click", () => {
    filter = "all"; injecting = false; selected = null; tradeoffs = true;
    $("filter").value = "all";
    $("inject").setAttribute("aria-pressed", "false");
    $("tradeoff").setAttribute("aria-pressed", "true");
    setHidden(false);
    setTree(true);
    setZoom("fill");
    setMode("blast");
  });

  buildTree();
  draw();
})();
