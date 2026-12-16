
// ── Demo D: the cracker ─────────────────────────────────────────────────────
// A JS port of the periodic-cipher attack in buttcrack (MIT, © 2026 diid,
// github.com/0xdiid/buttcrack), from src/buttcrack/ciphers/_periodic.py there:
// seed each period column by χ², then hill-climb every key position against
// the quadgram score of the WHOLE plaintext, because cross-column context is
// what recovers the last letters that per-column analysis alone always gets
// wrong. Candidates dedupe by resulting plaintext keeping the shortest key,
// so a 5-letter key and its 10-letter repeat collapse instead of competing.
(function () {
  var V = document.getElementById("demo-solve"); if (!V) return;
  var $ = function (id) { return document.getElementById(id); };
  var pt = $("sv-pt"), keyIn = $("sv-key"), ctOut = $("sv-ct"), gauge = $("sv-gauge"),
      go = $("sv-go"), machine = $("sv-machine");

  var ENG = [8.167,1.492,2.782,4.253,12.702,2.228,2.015,6.094,6.966,0.153,0.772,4.025,2.406,6.749,7.507,1.929,0.095,5.987,6.327,9.056,2.758,0.978,2.360,0.150,1.974,0.074];
  // The model is 4,000 quadgrams in frequency order with no counts, so a score
  // is derived from RANK on a Zipf curve. Only the ORDER of scores matters to a
  // hill-climb, and dropping the counts is 60% of the bytes. TOP is log10 of
  // the share "THAT" holds in the source corpus, FLOOR an unseen quadgram.
  // Both printed by tools/photos/gen-quadgram-table.ts, which builds the table.
  var TOP = -2.4773, FLOOR = -8.7282, ZIPF = 0.75;
  var MAX_KEY = 12, MAX_LETTERS = 900, PSEUDO = 40;
  var LOGP = null, HI = 0, model = null;
  // Reference English, scored once, is the "solved" end of the confidence
  // scale; FLOOR is the random end. Same calibration buttcrack does, and it
  // needs no data beyond the table already fetched.
  var REF = "ITWASTOTALLYINVISIBLEHOWISTHATPOSSIBLETHEYUSEDTHEEARTHSMAGNETICFIELDTHEINFORMATIONWASGATHEREDANDTRANSMITTEDUNDERGROUNDTOANUNKNOWNLOCATIONDOESLANGLEYKNOWABOUTTHISTHEYSHOULDITSBURIEDOUTTHERESOMEWHERE";

  function letters(s) { return (s || "").toUpperCase().replace(/[^A-Z]/g, ""); }
  function esc(s) { return String(s == null ? "" : s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;"); }
  function keyOf(sh) { var o = ""; for (var i = 0; i < sh.length; i++) o += String.fromCharCode(65 + sh[i]); return o; }

  function buildModel(text) {
    LOGP = new Map();
    for (var i = 0; i + 4 <= text.length; i += 4) LOGP.set(text.substr(i, 4), TOP - ZIPF * Math.log10(i / 4 + 1));
    HI = avg(REF);
  }
  function score(L) {
    if (L.length < 4) return FLOOR * Math.max(1, L.length);
    var t = 0;
    for (var i = 0; i + 4 <= L.length; i++) { var v = LOGP.get(L.substr(i, 4)); t += v === undefined ? FLOOR : v; }
    return t;
  }
  function avg(L) { var w = L.length - 3; return w <= 0 ? FLOOR : score(L) / w; }
  // Sample-size aware: a mean log-probability is noisy on short text, so shrink
  // it toward the random baseline. One lucky quadgram must not read as solved.
  function confidence(L) {
    var w = L.length - 3; if (w <= 0 || HI <= FLOOR) return 0;
    var shrunk = (w * (score(L) / w) + PSEUDO * FLOOR) / (w + PSEUDO);
    var mid = (FLOOR + HI) / 2, scale = (HI - FLOOR) / 6;
    return 1 / (1 + Math.exp(-(shrunk - mid) / scale));
  }
  function ioc(L) {
    var n = L.length; if (n < 2) return 0;
    var f = new Array(26).fill(0), i;
    for (i = 0; i < n; i++) f[L.charCodeAt(i) - 65]++;
    var s = 0; for (i = 0; i < 26; i++) s += f[i] * (f[i] - 1);
    return s / (n * (n - 1));
  }
  function chi2(L) {
    var n = L.length; if (!n) return Infinity;
    var f = new Array(26).fill(0), i;
    for (i = 0; i < n; i++) f[L.charCodeAt(i) - 65]++;
    var t = 0;
    for (i = 0; i < 26; i++) { var e = ENG[i] / 100 * n; t += (f[i] - e) * (f[i] - e) / e; }
    return t;
  }
  function columns(L, k) {
    var c = [], i; for (i = 0; i < k; i++) c.push("");
    for (i = 0; i < L.length; i++) c[i % k] += L[i];
    return c;
  }
  // Average column IoC, with each column shrunk toward the flat baseline by its
  // OWN sample size. Raw column IoC is a biased period detector: a longer
  // candidate key cuts the text into shorter slices, and IoC on a short slice
  // is a noisy estimate that scatters high, so the raw statistic drifts upward
  // with k and can hand a Caesar a key length of 12. Shrinking by a pseudocount
  // costs nothing when the slices are long and kills the noise when they are
  // short. FLAT is the textbook IoC of uniform random letters, not a fitted
  // number; PERIOD_PSEUDO is a judgement call, same shrinkage idea as
  // confidence() above.
  var FLAT = 0.0385, PERIOD_PSEUDO = 12;
  function colIoc(L, k) {
    var c = columns(L, k), s = 0, n = 0;
    for (var i = 0; i < k; i++) {
      var w = c[i].length; if (w < 2) continue;
      s += (w * ioc(c[i]) + PERIOD_PSEUDO * FLAT) / (w + PERIOD_PSEUDO); n++;
    }
    return n ? s / n : 0;
  }
  function decrypt(L, sh) {
    var k = sh.length, o = "";
    for (var i = 0; i < L.length; i++) o += String.fromCharCode((L.charCodeAt(i) - 65 - sh[i % k] + 26) % 26 + 65);
    return o;
  }
  function encrypt(L, sh) {
    var k = sh.length, o = "";
    for (var i = 0; i < L.length; i++) o += String.fromCharCode((L.charCodeAt(i) - 65 + sh[i % k]) % 26 + 65);
    return o;
  }
  // Step 2: one period column is a plain Caesar, so take the shift whose
  // decrypt sits closest to English letter frequencies.
  function seedColumn(col) {
    var bs = 0, bc = Infinity;
    for (var s = 0; s < 26; s++) {
      var p = "", i;
      for (i = 0; i < col.length; i++) p += String.fromCharCode((col.charCodeAt(i) - 65 - s + 26) % 26 + 65);
      var c = chi2(p);
      if (c < bc) { bc = c; bs = s; }
    }
    return bs;
  }
  // Step 3: 26 shifts at every position, keep anything that improves the whole
  // plaintext, repeat until a full pass changes nothing.
  function climb(L, sh) {
    var best = score(decrypt(L, sh)), improved = true, passes = 0, trail = [];
    while (improved && passes < 20) {
      improved = false; passes++;
      for (var p = 0; p < sh.length; p++) {
        var bs = sh[p];
        for (var s = 0; s < 26; s++) {
          if (s === bs) continue;
          sh[p] = s;
          var sc = score(decrypt(L, sh));
          if (sc > best) { best = sc; bs = s; improved = true; }
        }
        sh[p] = bs;
      }
      trail.push({ pass: passes, key: keyOf(sh), score: best });
    }
    return { score: best, shifts: sh, plain: decrypt(L, sh), trail: trail };
  }
  // Memoised per run: step 3 solves at the chart's pick and step 4 sweeps every
  // length, so without this the pick gets solved twice.
  var solved = null;
  function solveAt(L, k) {
    var hit = solved.get(k); if (hit) return hit;
    var seeded = columns(L, k).map(seedColumn);
    var seedKey = keyOf(seeded), seedScore = score(decrypt(L, seeded));
    var r = climb(L, seeded.slice());
    r.k = k; r.seedKey = seedKey; r.seedScore = seedScore;
    solved.set(k, r);
    return r;
  }

  // ── the "you" half ─────────────────────────────────────────────────────────
  function currentKey() { return letters(keyIn.value); }
  function currentText() { return letters(pt.value).slice(0, MAX_LETTERS); }
  function group5(s) { return s.replace(/(.{5})/g, "$1 ").trim(); }

  var cipherState = null;
  function renderYou() {
    var L = currentText(), k = currentKey();
    if (!L.length || !k.length) {
      ctOut.innerHTML = '<span class="lbl">' + (k.length ? "type a message" : "type a key") + "</span>";
      gauge.className = "sv-gauge"; gauge.textContent = "";
      cipherState = null; go.disabled = true; return;
    }
    var sh = [], i;
    for (i = 0; i < k.length; i++) sh.push(k.charCodeAt(i) - 65);
    var ct = encrypt(L, sh);
    cipherState = { plain: L, key: k, ct: ct };
    go.disabled = false;
    ctOut.innerHTML = '<span class="lbl">ciphertext </span><span class="ct">' + esc(group5(ct)) + "</span>";
    // The gauge is the whole point: a Vigenere solver is starved by letters PER
    // COLUMN, not by letters. Measured on this solver and this table: 20+ per
    // column solved every test case, 12 got 10 of 12, 8 got 6 of 12.
    var per = L.length / k.length;
    var cls = per >= 20 ? "ok" : per >= 12 ? "thin" : "bad";
    var verdict = per >= 20 ? "comfortable, this should solve."
      : per >= 12 ? "marginal, it may recover most of the key and miss a letter or two."
      : "too thin, expect it to fail and to say so.";
    gauge.className = "sv-gauge " + cls;
    gauge.textContent = L.length + " letters ÷ key of " + k.length + " = " + per.toFixed(1) + " letters per column · " + verdict;
  }

  // ── the machine half ───────────────────────────────────────────────────────
  function stepEl(n) { return $("sv-s" + n); }
  function setStep(n, state, html) {
    var el = stepEl(n);
    el.className = "sv-step" + (state ? " " + state : "");
    if (html != null) el.querySelector(".sv-body").innerHTML = html;
  }
  function resetSteps() {
    for (var i = 1; i <= 4; i++) setStep(i, "", "");
  }
  var wait = function (fn) { setTimeout(fn, 420); };

  function markKey(found, truth) {
    // Show the recovered key against the one the visitor chose, letter by
    // letter. Lengths can differ, which is itself a result worth seeing.
    var o = "";
    for (var i = 0; i < found.length; i++) {
      var same = truth && found[i] === truth[i % truth.length] && found.length === truth.length;
      o += same ? esc(found[i]) : "<i>" + esc(found[i]) + "</i>";
    }
    return o;
  }
  function diffPlain(got, want) {
    var o = "", i;
    for (i = 0; i < got.length; i++) o += (want && got[i] !== want[i]) ? "<b>" + esc(got[i]) + "</b>" : esc(got[i]);
    return o;
  }

  function run() {
    if (!cipherState) return;
    var state = cipherState, L = state.ct;
    machine.hidden = false;
    solved = new Map();
    resetSteps();

    // Step 1: period by column IoC.
    setStep(1, "live", '<span style="color:#9a6a16">measuring…</span>');
    wait(function () {
      var max = Math.min(MAX_KEY, Math.max(1, Math.floor(L.length / 2))), rows = [], k;
      for (k = 1; k <= max; k++) rows.push({ k: k, v: colIoc(L, k) });
      // Plain argmax, deliberately: this statistic finds the period UP TO A
      // MULTIPLE and cannot do better. A multiple of the true period slices
      // just as cleanly (every 10th letter of a 5-key text is still one
      // Caesar), and a key whose own letters repeat makes its half-length
      // score well too, since PALIMPSEST has P at both 0 and 5. Preferring the
      // shortest candidate inside some window was tried and is a tuned
      // constant that gets one of those two cases wrong whichever way it is
      // set. So step 1 reports the strongest length and says it is a starting
      // point; step 4 sweeps every length and resolves which multiple it was.
      var pick = rows.reduce(function (a, b) { return b.v > a.v ? b : a; });
      var top = Math.max.apply(null, rows.map(function (r) { return r.v; }));
      var html = '<div class="sv-bars">' + rows.map(function (r) {
        var w = Math.round(r.v / (top || 1) * 100);
        return '<span class="kk' + (r.k === pick.k ? " win" : "") + '">' + r.k + '</span>' +
          '<span class="bb' + (r.k === pick.k ? " win" : "") + '"><i style="width:' + w + '%"></i></span>' +
          '<span class="vv' + (r.k === pick.k ? " win" : "") + '">' + r.v.toFixed(3) + "</span>";
      }).join("") + "</div>" +
        '<div>each row slices the ciphertext into every-<i>k</i>th letter and averages the IoC of those slices, shrunk toward flat by how few letters each slice holds. flat ≈ .038, English ≈ .067. <b>key length ' + pick.k +
        "</b> is strongest, and this test only ever finds the period <em>up to a multiple</em>, since every-2<i>k</i>th letter of a <i>k</i>-key text is still one Caesar. step 4 settles which.</div>";
      setStep(1, "done", html);

      // Step 2: seed by chi-squared at that length.
      setStep(2, "live", '<span style="color:#9a6a16">solving ' + pick.k + " Caesars…</span>");
      wait(function () {
        var seeded = columns(L, pick.k).map(seedColumn), seedKey = keyOf(seeded);
        var seedPlain = decrypt(L, seeded);
        setStep(2, "done",
          '<div>each column is now a single Caesar. lowest χ² per column gives:</div>' +
          '<div class="sv-key" style="margin:3px 0">' + esc(seedKey) + "</div>" +
          '<div class="sv-plain">' + esc(seedPlain.slice(0, 160)) + (seedPlain.length > 160 ? "…" : "") + "</div>");

        // Step 3: hill-climb, then the full sweep for the ranked field.
        setStep(3, "live", '<span style="color:#9a6a16">climbing…</span>');
        wait(function () {
          var r = solveAt(L, pick.k);
          var trail = r.trail.map(function (t) {
            return "pass " + t.pass + " · <b>" + esc(t.key) + "</b> · score " + Math.round(t.score);
          }).join("<br>");
          var moved = r.seedKey === keyOf(r.shifts)
            ? "the climb changed nothing, χ² had already found every letter."
            : "the climb moved " + (function () {
                var n = 0, fk = keyOf(r.shifts);
                for (var i = 0; i < fk.length; i++) if (fk[i] !== r.seedKey[i]) n++;
                return n + (n === 1 ? " letter" : " letters");
              })() + " that per-column χ² had wrong.";
          setStep(3, "done",
            '<div style="font-family:var(--font-mono);font-size:8pt;line-height:1.5">seed · <b>' + esc(r.seedKey) + "</b> · score " + Math.round(r.seedScore) + "<br>" + trail + "</div>" +
            '<div style="margin-top:4px">' + moved + "</div>");

          // Step 4: sweep every length, dedupe by plaintext keeping the
          // shortest key, rank, and report against what the visitor chose.
          setStep(4, "live", '<span style="color:#9a6a16">ranking candidates…</span>');
          wait(function () {
            var byPlain = new Map(), k2;
            for (k2 = 1; k2 <= Math.min(MAX_KEY, Math.max(1, Math.floor(L.length / 2))); k2++) {
              var c = solveAt(L, k2), prev = byPlain.get(c.plain);
              if (!prev || k2 < prev.k) byPlain.set(c.plain, c);
            }
            var field = Array.from(byPlain.values()).sort(function (a, b) { return b.score - a.score; });
            var win = field[0], runner = field[1];
            var found = keyOf(win.shifts), conf = confidence(win.plain), got = win.plain;
            var exact = got === state.plain;
            var wrong = 0, i;
            for (i = 0; i < got.length; i++) if (got[i] !== state.plain[i]) wrong++;
            var cls = exact ? "hit" : wrong <= got.length * 0.15 ? "near" : "mis";
            var msg = exact
              ? "<b>solved.</b> it recovered your key from the ciphertext alone."
              : cls === "near"
                ? "<b>close.</b> " + wrong + " of " + got.length + " letters wrong, the marked ones. more text would finish it."
                : "<b>failed.</b> not enough text per column for the statistics to separate the right key from a plausible wrong one.";
            // The chart reads one statistic; the sweep is the answer. When they
            // disagree, say so rather than quietly overwrite step 1, since the chart
            // landing on a multiple is the expected reason, not a failure.
            if (win.k !== pick.k) {
              msg += " (the sweep landed on key length <b>" + win.k + "</b> where the chart read <b>" + pick.k + "</b>" +
                (pick.k % win.k === 0 ? ", exactly the multiple step 1 warned about" : "") + ".)";
            }
            setStep(4, "done",
              '<div class="sv-metrics">' +
                "<span>key found <b>" + markKey(found, state.key) + "</b></span>" +
                "<span>your key <b>" + esc(state.key) + "</b></span>" +
                "<span>confidence <b>" + conf.toFixed(2) + "</b></span>" +
                "<span>IoC <b>" + ioc(got).toFixed(3) + "</b></span>" +
                "<span>margin over runner-up <b>" + (runner ? Math.round(win.score - runner.score) : "—") + "</b></span>" +
              "</div>" +
              '<div class="sv-plain">' + diffPlain(got, state.plain) + "</div>" +
              '<div class="sv-final ' + cls + '">' + msg + "</div>");
          });
        });
      });
    });
  }

  var loading = false;
  go.addEventListener("click", function () {
    if (loading) return;
    if (LOGP) { run(); return; }
    // The quadgram model is fetched on the first press rather than shipped in
    // the page: 16 KB raw, ~8 KB over the wire, and most visitors never click.
    loading = true;
    var label = go.textContent;
    go.textContent = "fetching the quadgram model (16 KB)…";
    fetch("/lwe/quadgrams.txt").then(function (r) {
      if (!r.ok) throw new Error("HTTP " + r.status);
      return r.text();
    }).then(function (t) {
      buildModel(letters(t));
      go.textContent = label; loading = false;
      run();
    })["catch"](function () {
      go.textContent = label; loading = false;
      machine.hidden = false;
      setStep(1, "done", '<span style="color:#c43636">could not fetch the quadgram model, so there is nothing to score against. try again in a moment.</span>');
    });
  });

  pt.addEventListener("input", renderYou);
  keyIn.addEventListener("input", renderYou);
  var SV = {
    kryptos: { pt: "Between subtle shading and the absence of light lies the nuance of illusion. It was totally invisible. How is that possible? They used the earths magnetic field. The information was gathered and transmitted underground to an unknown location.", key: "PALIMPSEST" },
    casual: { pt: "I think we should probably get dinner somewhere downtown before the show starts, because the place next to the theater is always packed on a Friday night and I do not want to stand around waiting for a table again.", key: "LEMON" },
    thin: { pt: "Attack at dawn on the eastern bridge.", key: "PALIMPSEST" }
  };
  [].forEach.call(V.querySelectorAll(".preset[data-sv]"), function (b) {
    b.addEventListener("click", function () {
      var p = SV[b.getAttribute("data-sv")];
      pt.value = p.pt; keyIn.value = p.key;
      machine.hidden = true; resetSteps(); renderYou();
    });
  });
  renderYou();
})();
