
(function () {
  // ── Demo A: Vigenère workbench ──────────────────────────────────────────────
  var $ = function (id) { return document.getElementById(id); };
  var PRE = {
    plain: { pt: "ATTACK AT DAWN", key: "LEMON", alpha: "ABCDEFGHIJKLMNOPQRSTUVWXYZ" },
    k1: { pt: "BETWEEN SUBTLE SHADING AND THE ABSENCE OF LIGHT", key: "PALIMPSEST", alpha: "KRYPTOSABCDEFGHIJLMNQUVWXZ" },
    k2: { pt: "IT WAS TOTALLY INVISIBLE HOWS THAT POSSIBLE", key: "ABSCISSA", alpha: "KRYPTOSABCDEFGHIJLMNQUVWXZ" }
  };
  function clean(s, A) { s = (s || "").toUpperCase(); var o = ""; for (var i = 0; i < s.length; i++) if (A.indexOf(s[i]) >= 0) o += s[i]; return o; }
  function vig(input, key, A, decrypt, mode) {
    A = A || "ABCDEFGHIJKLMNOPQRSTUVWXYZ"; var n = A.length;
    if (n < 2 || new Set(A.split("")).size !== n) return { err: "alphabet must be distinct letters" };
    input = clean(input, A); key = clean(key, A);
    if (!input.length) return { err: "type some text" };
    if (!key.length) return { err: "type a key" };
    var out = "", ks = "";
    for (var i = 0; i < input.length; i++) {
      var k;
      if (mode === "autokey") { k = i < key.length ? key[i] : (decrypt ? out[i - key.length] : input[i - key.length]); }
      else if (mode === "running") { k = i < key.length ? key[i] : key[i % key.length]; }
      else { k = key[i % key.length]; }
      var ii = A.indexOf(input[i]), ki = A.indexOf(k);
      var oi = decrypt ? (ii - ki + n) % n : (ii + ki) % n;
      out += A[oi]; ks += k;
    }
    return { input: input, ks: ks, out: out };
  }
  function renderWB() {
    var pt = $("wb-pt").value, key = $("wb-key").value, A = $("wb-alpha").value.toUpperCase(),
        mode = $("wb-mode").value, dec = D.querySelector('input[name="wb-dir"]:checked').value === "dec";
    var r = vig(pt, key, A, dec, mode);
    var out = $("wb-out"), note = $("wb-note");
    if (r.err) { out.innerHTML = '<span class="lbl">' + esc(r.err) + '</span>'; note.textContent = ""; return; }
    var lab = dec ? { a: "cipher ", b: "plain " } : { a: "plain  ", b: "cipher" };
    // escaped because the ALPHABET is a text field: clean() keeps whatever
    // characters the alphabet declares, so an alphabet of "<SCRIPT>" (eight
    // distinct characters, which is all vig() checks) makes the ciphertext
    // markup. Self-inflicted, but there is no reason to hand innerHTML the
    // one string on the page a visitor can steer.
    out.innerHTML =
      '<span class="lbl">' + lab.a + '</span><span class="pt">' + esc(r.input) + '</span>\n' +
      '<span class="lbl">key    </span><span class="ks">' + esc(r.ks) + '</span>\n' +
      '<span class="lbl">' + lab.b + ' </span><span class="ct">' + esc(r.out) + '</span>';
    note.textContent = mode === "autokey" ? "autokey: the keystream extends with the message, so no repeat and no period." :
      mode === "running" ? "running key: a long key text, used once (no repeat if it's long enough)." :
      "repeating key: the period (key length) is what Kasiski/Friedman attacks recover.";
  }
  var D = document;
  ["wb-pt", "wb-key", "wb-alpha"].forEach(function (id) { $(id).addEventListener("input", renderWB); });
  $("wb-mode").addEventListener("change", renderWB);
  D.querySelectorAll('input[name="wb-dir"]').forEach(function (r) { r.addEventListener("change", renderWB); });
  D.querySelectorAll("#demo-wb .preset").forEach(function (b) { b.addEventListener("click", function () {
    var p = PRE[b.dataset.pre]; $("wb-pt").value = p.pt; $("wb-key").value = p.key; $("wb-alpha").value = p.alpha;
    $("wb-mode").value = "repeat"; D.querySelector('input[name="wb-dir"][value="enc"]').checked = true; renderWB();
  }); });
  renderWB();

  // ── Demo B: statistics ──────────────────────────────────────────────────────
  var ENG = [8.2,1.5,2.8,4.3,12.7,2.2,2.0,6.1,7.0,0.15,0.77,4.0,2.4,6.7,7.5,1.9,0.095,6.0,6.3,9.1,2.8,0.98,2.4,0.15,2.0,0.074];
  var ST = {
    eng: "the index of coincidence measures how lumpy a letter distribution is real english spikes hard on e t a o i n",
    rand: "qxzjkvbwftplmdghcsnryueoai mlkqzxwjvbnghtfdcsy ueoiar plqmzxkwjvbn ghtfdscy ueoair",
    vig: "EMUFPHZLRFAXYUSDJKZLDKRNSHGNFIVJYQTQUXQBQVYUVLLTREVJYQTMKYRDMFD"
  };
  function ioc(t) { t = (t || "").toUpperCase().replace(/[^A-Z]/g, ""); var N = t.length; if (N < 2) return { v: 0, N: N, f: new Array(26).fill(0) };
    var f = new Array(26).fill(0); for (var i = 0; i < N; i++) f[t.charCodeAt(i) - 65]++;
    var s = 0; for (var j = 0; j < 26; j++) s += f[j] * (f[j] - 1);
    return { v: s / (N * (N - 1)), N: N, f: f };
  }
  function chi(f, N) { var c = 0; for (var i = 0; i < 26; i++) { var e = ENG[i] / 100 * N; if (e > 0) c += (f[i] - e) * (f[i] - e) / e; } return c; }
  function renderStat() {
    var r = ioc($("st-in").value);
    $("st-ioc").textContent = r.N < 2 ? "—" : r.v.toFixed(4);
    $("st-n").textContent = r.N;
    $("st-chi").textContent = "χ² vs English: " + (r.N < 2 ? "—" : Math.round(chi(r.f, r.N)));
    var max = Math.max.apply(null, r.f.concat([1]));
    $("st-freq").innerHTML = r.f.map(function (c) { return '<i style="height:' + Math.round(c / max * 46) + 'px"></i>'; }).join("");
    var v = $("st-verdict");
    if (r.N < 20) { v.className = "st-verdict mid"; v.textContent = "need more text for a stable reading."; }
    else if (r.v >= 0.060) { v.className = "st-verdict rl"; v.innerHTML = "<b>English-shaped</b> (IoC ≈ .067): looks like a solved / single-alphabet text. signal!"; }
    else if (r.v <= 0.045) { v.className = "st-verdict iqw"; v.innerHTML = "<b>flat / noisy</b> (IoC ≈ .038): random, or still polyalphabetic. keep cranking."; }
    else { v.className = "st-verdict mid"; v.innerHTML = "<b>partial structure</b>, between random and English. maybe a Vigenère with a very short key. a transposition or a one-alphabet substitution would still read English-shaped, since IoC only counts repeated letters and ignores both their order and their names."; }
  }
  $("st-in").addEventListener("input", renderStat);
  D.querySelectorAll("#demo-stat .preset").forEach(function (b) { b.addEventListener("click", function () { $("st-in").value = ST[b.dataset.st]; renderStat(); }); });
  renderStat();

  // ── Demo C: the cranking workbench (composable pipeline) ────────────────────
  var AZ = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
  function esc(s) { return String(s == null ? "" : s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/"/g, "&quot;"); }
  function caesar(t, shift, dec) {
    t = clean(t, AZ); var s = (((+shift || 0) % 26) + 26) % 26; if (dec) s = (26 - s) % 26;
    var o = ""; for (var i = 0; i < t.length; i++) o += AZ[(AZ.indexOf(t[i]) + s) % 26]; return { out: o };
  }
  function substitute(t, cipher, dec) {
    cipher = (cipher || "").toUpperCase().replace(/[^A-Z]/g, "");
    if (cipher.length !== 26 || new Set(cipher.split("")).size !== 26) return { err: "substitution alphabet needs 26 distinct letters" };
    t = clean(t, AZ); var o = "";
    for (var i = 0; i < t.length; i++) { var c = t[i]; o += dec ? AZ[cipher.indexOf(c)] : cipher[AZ.indexOf(c)]; }
    return { out: o };
  }
  function transpose(t, kw, dec) {
    t = clean(t, AZ); kw = clean(kw, AZ); var C = kw.length;
    if (C < 2) return { err: "transposition needs a keyword of 2+ letters" };
    if (!t.length) return { err: "type some text" };
    var idx = []; for (var i = 0; i < C; i++) idx.push(i);
    idx.sort(function (a, b) { return kw[a] === kw[b] ? a - b : (kw[a] < kw[b] ? -1 : 1); });
    var rows = Math.ceil(t.length / C);
    if (!dec) {
      var o = "";
      for (var r = 0; r < C; r++) { var col = idx[r]; for (var row = 0; row < rows; row++) { var p = row * C + col; if (p < t.length) o += t[p]; } }
      return { out: o };
    }
    var full = t.length % C || C, colLen = new Array(C);
    for (var cc = 0; cc < C; cc++) colLen[cc] = cc < full ? rows : rows - 1;
    var grid = new Array(C), pp = 0;
    for (var rr = 0; rr < C; rr++) { var k = idx[rr]; grid[k] = t.substr(pp, colLen[k]); pp += colLen[k]; }
    var o2 = "";
    for (var row2 = 0; row2 < rows; row2++) for (var c2 = 0; c2 < C; c2++) if (row2 < grid[c2].length) o2 += grid[c2][row2];
    return { out: o2 };
  }
  function freshStage(type) {
    if (type === "transposition") return { type: type, dir: "dec", kw: "KRYPTOS" };
    if (type === "substitution") return { type: type, dir: "dec", cipher: "KRYPTOSABCDEFGHIJLMNQUVWXZ" };
    if (type === "caesar") return { type: type, dir: "dec", shift: "9" };
    return { type: "vigenere", dir: "dec", key: "PALIMPSEST", alpha: "KRYPTOSABCDEFGHIJLMNQUVWXZ", mode: "repeat" };
  }
  var stages = [freshStage("vigenere")];
  function runStage(text, st) {
    if (st.type === "vigenere") { var r = vig(text, st.key, st.alpha || AZ, st.dir === "dec", st.mode); return r.err ? r : { out: r.out }; }
    if (st.type === "transposition") return transpose(text, st.kw, st.dir === "dec");
    if (st.type === "substitution") return substitute(text, st.cipher, st.dir === "dec");
    if (st.type === "caesar") return caesar(text, st.shift, st.dir === "dec");
    return { err: "unknown operation" };
  }
  function paramsHTML(st) {
    if (st.type === "vigenere") return '<input data-k="key" value="' + esc(st.key) + '" placeholder="key" style="width:88px"><input data-k="alpha" value="' + esc(st.alpha) + '" placeholder="alphabet" style="width:148px"><select data-k="mode" aria-label="key mode"><option value="repeat"' + (st.mode === "repeat" ? " selected" : "") + '>repeat</option><option value="autokey"' + (st.mode === "autokey" ? " selected" : "") + '>autokey</option><option value="running"' + (st.mode === "running" ? " selected" : "") + '>running</option></select>';
    if (st.type === "transposition") return '<input data-k="kw" value="' + esc(st.kw) + '" placeholder="column keyword" style="width:150px">';
    if (st.type === "substitution") return '<input data-k="cipher" value="' + esc(st.cipher) + '" placeholder="26-letter cipher alphabet" style="width:232px">';
    if (st.type === "caesar") return '<span style="font-size:8.5pt;color:#6b7280">shift</span><input data-k="shift" value="' + esc(st.shift) + '" style="width:42px" inputmode="numeric">';
    return "";
  }
  function renderStages() {
    $("cr-stages").innerHTML = stages.map(function (st, i) {
      var opts = ["vigenere", "transposition", "substitution", "caesar"].map(function (tp) { return '<option value="' + tp + '"' + (st.type === tp ? " selected" : "") + '>' + tp + '</option>'; }).join("");
      return '<div class="p5" data-i="' + i + '"><span class="vi">' + (i + 1) + '</span>' +
        '<select class="dz" aria-label="operation">' + opts + '</select>' +
        '<select class="r8" aria-label="direction"><option value="enc"' + (st.dir === "enc" ? " selected" : "") + '>enc</option><option value="dec"' + (st.dir === "dec" ? " selected" : "") + '>dec</option></select>' +
        '<span class="d8">' + paramsHTML(st) + '</span>' +
        '<span class="yg"><button class="ew" title="move up"' + (i === 0 ? " disabled" : "") + '>↑</button><button class="ue" title="move down"' + (i === stages.length - 1 ? " disabled" : "") + '>↓</button><button class="uy" title="remove">✕</button></span></div>';
    }).join("");
  }
  function pad(s, n) { s = String(s); while (s.length < n) s += " "; return s; }
  function runCrank() {
    var out = $("cr-out"), note = $("cr-note"), cur = clean($("cr-in").value, AZ);
    if (!cur.length) { out.innerHTML = '<span class="lbl">paste some text above</span>'; note.textContent = ""; return; }
    // cur is A-Z on the way in, but a vigenere stage draws its output from that
    // stage's own alphabet field, so from stage 2 onward it is whatever text the
    // visitor typed there. Escape every interpolation rather than reason about
    // which line is still clean.
    var lines = ['<span class="lbl">' + pad("input", 7) + '</span><span class="pt">' + esc(cur) + '</span>'];
    for (var i = 0; i < stages.length; i++) {
      var st = stages[i], r = runStage(cur, st);
      if (r.err) { out.innerHTML = lines.join("\n") + '\n<span class="lbl">stage ' + (i + 1) + ": " + esc(r.err) + '</span>'; note.textContent = ""; return; }
      cur = r.out;
      var tag = st.type + " " + st.dir + (st.type === "vigenere" ? " " + st.mode : "");
      lines.push('<span class="lbl">' + pad("#" + (i + 1), 7) + '</span><span class="ks">' + esc(cur) + '</span>  <span class="lbl">' + esc(tag) + '</span>');
    }
    lines[lines.length - 1] = lines[lines.length - 1].replace('class="ks"', 'class="ct"');
    out.innerHTML = lines.join("\n");
    note.textContent = "the pipeline runs top to bottom; swap a Vigenère and a transposition to flip “Vig first” vs “Vig last.” to decode, set each stage to dec, in the reverse of how it was encoded.";
  }
  $("cr-in").addEventListener("input", runCrank);
  function onStageEdit(e) {
    var row = e.target.closest(".p5"); if (!row) return; var i = +row.dataset.i;
    if (e.target.classList.contains("dz")) { stages[i] = freshStage(e.target.value); renderStages(); runCrank(); return; }
    if (e.target.classList.contains("r8")) { stages[i].dir = e.target.value; runCrank(); return; }
    var k = e.target.dataset.k; if (k) { stages[i][k] = e.target.value; runCrank(); }
  }
  $("cr-stages").addEventListener("input", onStageEdit);
  $("cr-stages").addEventListener("change", onStageEdit);
  $("cr-stages").addEventListener("click", function (e) {
    var row = e.target.closest(".p5"); if (!row) return; var i = +row.dataset.i, t;
    if (e.target.classList.contains("uy")) { stages.splice(i, 1); if (!stages.length) stages.push(freshStage("vigenere")); }
    else if (e.target.classList.contains("ew") && i > 0) { t = stages[i]; stages[i] = stages[i - 1]; stages[i - 1] = t; }
    else if (e.target.classList.contains("ue") && i < stages.length - 1) { t = stages[i]; stages[i] = stages[i + 1]; stages[i + 1] = t; }
    else return;
    renderStages(); runCrank();
  });
  $("cr-add").addEventListener("click", function () { stages.push(freshStage("transposition")); renderStages(); runCrank(); });
  function q3(key) { return { type: "vigenere", dir: "dec", key: key, alpha: "KRYPTOSABCDEFGHIJLMNQUVWXZ", mode: "repeat" }; }
  var CRANK_PRE = {
    k1: { in: "EMUFPHZLRFAXYUSDJKZLDKRNSHGNFIVJ", stages: [freshStage("vigenere")] },
    trans: { in: "ATTACKATDAWN", stages: [{ type: "transposition", dir: "enc", kw: "ZEBRA" }, { type: "vigenere", dir: "enc", key: "LEMON", alpha: AZ, mode: "repeat" }] },
    vigfirst: { in: "ATTACKATDAWN", stages: [{ type: "vigenere", dir: "enc", key: "LEMON", alpha: AZ, mode: "repeat" }, { type: "transposition", dir: "enc", kw: "ZEBRA" }] },
    // Paradigm's official ciphertexts. Each recipe decodes byte-exact through
    // this page's own vig() and transpose() (checked 2026-11-09), and PK4's
    // UNDERLAY ranks to the emit order the puzzle used, [6,2,3,5,1,4,0,7].
    pk3: { in: "HWZTRPPVHZLHRBQBQOMZBACNOTHLYGBATBTKHERQHRVZWWXCTZLRRVZCROHCIOTBVJKCALNKFJHEIMKUHJPFNVBCGQYNZMOHGBUTDPTJTDSUBOLYPLSKIEMANXMFNDBCTNRTLLVQOXUBPAXQUVDNXUMCIFOGETZWHJDIWDBWQFXAOMWBBCQXYZFZBTRIQMYOFFMVWSFLPTHFFQUINGLAMSQJOPUESPIQGZZCTJVRLQMIIRROOGBWNPQMXFQDVFTCVGNRIXQKUYYKBRTWPCDHLAWC", stages: [q3("ORDINATE"), q3("PENTIMENTO")] },
    pk4: { in: "YOVISYUAFKUQNRJQLZTAZTMQOUKELJKCYUWIDSPSWRJRUEZNIFPUMUHQFFVBGOBEPWNTZGKVUTOVFSADUJUAYGWKQYOGNKHZVQMEWHSJGJFOBPHXKAPEXPWRJTSPSIJLCSXYTLDFBNZNPUAZNBZPKRFCUZDDZHZULZVPVWCXSIUVSCCFATGSJPNIGCJVTMUPTCGRTOFRXWCYKOMXOJKCECRUCKBDCIYJ", stages: [q3("OCHRE"), q3("VERDIGRIS"), { type: "transposition", dir: "dec", kw: "UNDERLAY" }] },
    pk8: { in: "COPVEJJVSVURTVIPYOTPLHGBTMAUCCPESIWIGZBWSJPKTRPUEKQFIFCLHMXTHIMHWOYIGURBOMPARCVXVKBDDVBVHDRHGCVNWWVLBMYWMWHICFIXZWBVZYCQGNOGJGUMLNPUTHQCXNWPQZOIRJZGSWVPY", stages: [q3("METE"), q3("METER"), q3("METIER"), q3("MASTERY")] }
  };
  D.querySelectorAll("#demo-crank .preset[data-crank]").forEach(function (b) {
    b.addEventListener("click", function () { var p = CRANK_PRE[b.dataset.crank]; $("cr-in").value = p.in; stages = JSON.parse(JSON.stringify(p.stages)); renderStages(); runCrank(); });
  });
  renderStages(); runCrank();
})();
