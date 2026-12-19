
(function(){
  // Measured with @noble/post-quantum 0.6.1 on an M3 Max under Node 26.
  // sign is the median of 5 runs of 300 signatures over this site's real
  // signature base; ML-DSA is rejection-sampled, so it varies by design.
  var ROWS = [
    { n: "Ed25519",      bytes: 88,    sign: 0.05,    now: true },
    { n: "ML-DSA-44",    bytes: 3228,  sign: 8.58 },
    // workerd 2026-09-26 behind webcrypto_modern_algorithms, same M3 Max,
    // 2026-10-01: median of 9 runs of 2,000 signatures, wall-clock per request
    // differenced against an empty one (a Worker's clock is frozen inside it).
    { n: "ML-DSA-44 (workerd)", bytes: 3228, sign: 0.12, native: true },
    { n: "SLH-DSA-128s", bytes: 10476, sign: 2650 },
    { n: "SLH-DSA-128f", bytes: 22784, sign: 132.34 }
  ];
  var NOTE = {
    bytes: "Base64-encoded signature size inside the Signature header. Common HTTP servers cap total request headers at 8KB, so both hash-based rows fail.",
    sign: "Log scale. Blue bars show single-threaded JavaScript on an M3 Max. The amber bar shows native ML-DSA-44 in workerd on the same machine: 72x faster at 3,228 bytes."
  };
  var host = document.getElementById("pqc-demo");
  if (!host) return;
  var list = host.querySelector(".wcy"), read = host.querySelector(".j2k");
  var metric = "bytes";

  // Grouped by hand: the first Intl call in a renderer process loads ICU data,
  // about 10 ms of the first page of a visit (gotcha 92). Integers only.
  function commas(n) { return String(n).replace(/\B(?=(\d{3})+$)/g, ","); }

  function fmt(v) {
    if (metric === "bytes") return commas(v) + " B";
    // a native ML-DSA result can land well under 0.01ms, where two decimals
    // would round a real measurement down to "0.00".
    var s = v < 1 ? v.toPrecision(2) : v < 100 ? v.toFixed(1) : commas(Math.round(v));
    return s + " ms";
  }
  // bytes read honestly on a linear scale; sign times span microseconds to
  // seconds, where linear would collapse every fast row into nothing.
  function width(v, max) {
    if (metric === "bytes") return (v / max) * 100;
    // floor at 1us so a sub-microsecond result cannot produce a negative width
    var lo = Math.log10(Math.max(v, 0.001) * 1000);
    return Math.max(2, (lo / Math.log10(max * 1000)) * 100);
  }
  function render() {
    var max = ROWS.reduce(function (m, r) { return Math.max(m, r[metric]); }, 0);
    list.innerHTML = ROWS.map(function (r) {
      return '<li class="' + (r.now ? "now" : r.native ? "native" : "") + '"><span class="n">' + r.n +
        '</span><span class="t" style="width:' + width(r[metric], max).toFixed(1) +
        '%"></span><span class="v">' + fmt(r[metric]) + "</span></li>";
    }).join("");
    read.textContent = NOTE[metric];
  }
  [].forEach.call(host.querySelectorAll(".qbw button"), function (b) {
    b.addEventListener("click", function () {
      metric = b.getAttribute("data-metric");
      [].forEach.call(host.querySelectorAll(".qbw button"), function (o) {
        o.classList.toggle("on", o === b);
      });
      render();
    });
  });
  render();

  // Chrome puts ML-DSA in WebCrypto behind chrome://flags/#webcrypto-pqc. If the
  // reader has it on, let their hardware answer "how much of 8.58ms was the JIT?"
  // rather than asserting a speedup this page never measured.
  var nativeBox = host.querySelector(".ein");
  var BASE = new TextEncoder().encode(
    '"@authority": example.com\n"signature-agent": "https://aadhar.sh/"\n' +
    '"@signature-params": ("@authority" "signature-agent");created=1785186311;' +
    'keyid="rn-mldsa-2026-07-27";alg="ml-dsa-44";tag="web-bot-auth"');

  function show(msg) { nativeBox.hidden = false; nativeBox.innerHTML = msg; }

  crypto.subtle.generateKey({ name: "ML-DSA-44" }, true, ["sign", "verify"]).then(function (key) {
    show('<button type="button" class="xp-button compact r29">Run native ML-DSA-44 benchmark</button>' +
         '<span class="nla">Your browser supports native ML-DSA. Click to time 200 signatures on your hardware.</span>');
    nativeBox.querySelector(".r29").addEventListener("click", function (e) {
      e.target.disabled = true;
      e.target.textContent = "signing\u2026";
      // yield first so the button repaints before the main thread is busy
      setTimeout(function () {
        var alg = { name: "ML-DSA-44" }, warm = [];
        for (var i = 0; i < 20; i++) warm.push(crypto.subtle.sign(alg, key.privateKey, BASE));
        Promise.all(warm).then(function () {
          var t0 = performance.now(), runs = [];
          for (var j = 0; j < 200; j++) runs.push(crypto.subtle.sign(alg, key.privateKey, BASE));
          return Promise.all(runs).then(function (sigs) {
            var ms = (performance.now() - t0) / 200;
            ROWS.push({
              n: "ML-DSA-44 (browser)",
              bytes: Math.ceil(sigs[0].byteLength / 3) * 4,
              sign: ms, native: true,
            });
            metric = "sign";
            [].forEach.call(host.querySelectorAll(".qbw button"), function (o) {
              o.classList.toggle("on", o.getAttribute("data-metric") === "sign");
            });
            render();
            show('<span class="nla"><b>' + (ms < 0.1 ? ms.toPrecision(2) : ms.toFixed(2)) +
                 "ms</b> per native signature vs. 8.58ms in JavaScript (about <b>" +
                 Math.round(8.58 / ms) + "x</b> faster). Wire size stays at " + commas(sigs[0].byteLength) +
                 " raw bytes because FIPS 204 fixes it.</span>");
          });
        }).catch(function () { show('<span class="nla">The native run failed partway.</span>'); });
      }, 30);
    });
  }).catch(function () {
    show('<span class="nla">Your browser doesn\'t have native ML-DSA enabled. Chrome gates it behind ' +
         '<code>chrome://flags/#webcrypto-pqc</code>; enable that flag and reload to compare native speed ' +
         'against JavaScript.</span>');
  });

  // Read the site's own key directory so the page cannot drift from the key
  // the bot actually signs with.
  var live = document.querySelector("#pqc-live .aru");
  if (!live) return;
  fetch("/.well-known/http-message-signatures-directory").then(function (r) {
    return r.json();
  }).then(function (dir) {
    var akp = (dir.keys || []).filter(function (k) { return k.kty === "AKP"; })[0];
    var ed = (dir.keys || []).filter(function (k) { return k.crv === "Ed25519"; })[0];
    if (!akp) {
      live.innerHTML = (ed ? "<b>" + ed.kid + "</b> &middot; kty " + ed.crv + " &middot; <b>32 bytes</b>, and the only key this bot signs with.<br>" : "") +
        "<span style='font-family:var(--d)'>No AKP key: the ML-DSA label was retired on 2026-08-15. See below.</span>";
      return;
    }
    var raw = atob(akp.pub.replace(/-/g, "+").replace(/_/g, "/"));
    live.innerHTML =
      "<b>" + akp.kid + "</b> &middot; kty " + akp.kty + " &middot; alg " + akp.alg +
      " &middot; <b>" + commas(raw.length) + " bytes</b> of public key" +
      (ed ? "<br><b>" + ed.kid + "</b> &middot; kty " + ed.crv + " &middot; <b>32 bytes</b>, and the one your verifier should use" : "") +
      "<br>" + akp.pub.slice(0, 96) + "&hellip; <span style='font-family:var(--d)'>(" +
      commas(akp.pub.length) + " base64url chars)</span>";
  }).catch(function () {
    live.textContent = "Couldn't read the key directory from here.";
  });
})();
