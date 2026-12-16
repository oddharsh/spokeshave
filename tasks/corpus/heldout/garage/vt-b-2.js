
setTimeout(() => {
  const yn = { yes: '<span class="y v">YES: the transition ran</span>',
               no: '<span class="n v">NO: pagereveal fired with no ViewTransition</span>',
               "no-event": '<span class="n v">NO: pagereveal never fired (older engine)</span>' };
  let swap = "unknown";
  try { const s = sessionStorage.getItem("vt-min-swap"); swap = s === "1" ? "yes" : s === "0" ? "no" : "unknown"; } catch (_) {}
  document.getElementById("verdict").innerHTML =
    "this navigation transitioned: " + yn[window.__vtReveal] + "<br>" +
    "page A saw a ViewTransition at swap-out: <span class=v>" + swap + "</span>";
}, 50);
