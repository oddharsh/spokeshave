
(function(){
  var B = document.getElementById("cr-bench");
  if (!B) return;
  var S = function(b1, b2, held, claim, m1, m2){ return { b1: b1, b2: b2, held: held, claim: claim, m1: m1, m2: m2 }; };
  var start = S("pending on s1", "none", "b1", "b1", "", "");
  var plain = [
    ["Start. b1 is pending on s1, and both stores hold s1 for it.", start],
    ["approve reads the record: pending.", start],
    ["decline reads the record: pending.", start],
    ["decline writes the record back as declined.", S("declined on s1", "none", "b1", "b1", "", "")],
    ["approve writes its own copy back as confirmed. Its copy still says pending, and KV can&apos;t tell, so the decline is gone.", S("confirmed on s1", "none", "b1", "b1", "", "")],
    ["approve mails b1 an invite.", S("confirmed on s1", "none", "b1", "b1", "invite", "")],
    ["decline deletes held:s1. The delete doesn&apos;t check the record.", S("confirmed on s1", "none", "none", "b1", "invite", "")],
    ["decline drops b1&apos;s claim on s1. The claim belongs to b1, so the id check passes.", S("confirmed on s1", "none", "none", "none", "invite", "")],
    ["decline mails b1 a decline. b1 now holds an invite and a decline.", S("confirmed on s1", "none", "none", "none", "invite, decline", "")],
    ["b2 sees s1 free on /slots and starts a booking.", S("confirmed on s1", "pending on s1", "none", "none", "invite, decline", "")],
    ["b2 claims s1 in the Durable Object. Nobody holds it.", S("confirmed on s1", "pending on s1", "none", "b2", "invite, decline", "")],
    ["b2 holds s1 and the host gets an approval request for it.", S("confirmed on s1", "pending on s1", "b2", "b2", "invite, decline", "requested")]
  ];
  var cas = plain.slice(0, 4).concat([
    ["approve&apos;s compare-and-set finds declined where it read pending. The write loses and approve stops without mailing.", S("declined on s1", "none", "b1", "b1", "", "")],
    ["decline deletes held:s1.", S("declined on s1", "none", "none", "b1", "", "")],
    ["decline drops b1&apos;s claim on s1.", S("declined on s1", "none", "none", "none", "", "")],
    ["decline mails b1 a decline.", S("declined on s1", "none", "none", "none", "decline", "")],
    ["b2 sees s1 free on /slots and starts a booking.", S("declined on s1", "pending on s1", "none", "none", "decline", "")],
    ["b2 claims s1 in the Durable Object.", S("declined on s1", "pending on s1", "none", "b2", "decline", "")],
    ["b2 holds s1 and the host gets an approval request for it.", S("declined on s1", "pending on s1", "b2", "b2", "decline", "requested")]
  ]);
  var ROWS = [["b1", "KV booking:b1"], ["b2", "KV booking:b2"], ["held", "KV held:s1"], ["claim", "DO claim on s1"], ["m1", "mail to b1"], ["m2", "mail to b2"]];
  var i = 0, box = document.getElementById("cr-cas");
  var steps = function(){ return box.checked ? cas : plain; };
  var stores = document.getElementById("cr-stores"), cap = document.getElementById("cr-step"), ver = document.getElementById("cr-verdict");
  stores.innerHTML = ROWS.map(function(r){ return '<div class="cr-cell" data-k="' + r[0] + '"><span class="cr-name">' + r[1] + '</span><code></code></div>'; }).join("");
  function draw(){
    var t = steps(), now = t[i][1], was = t[Math.max(0, i - 1)][1];
    cap.innerHTML = "<b>Step " + i + " of " + (t.length - 1) + ".</b> " + t[i][0];
    ROWS.forEach(function(r){
      var c = stores.querySelector('[data-k="' + r[0] + '"]');
      c.querySelector("code").textContent = now[r[0]] || "nothing";
      c.classList.toggle("moved", i > 0 && now[r[0]] !== was[r[0]]);
    });
    if (i < t.length - 1) { ver.className = "cr-verdict"; ver.textContent = ""; return; }
    var two = now.b1.indexOf("confirmed") === 0 && now.b2.indexOf("pending") === 0;
    ver.className = "cr-verdict " + (two ? "bad" : "good");
    ver.textContent = two
      ? "NoDoubleBooking breaks: b1 is confirmed on s1 and b2 is asking for s1. NoMixedSignals breaks too."
      : "Every property holds: b1 is declined, b2 is the only live booking on s1, and b1 was told one thing.";
  }
  document.getElementById("cr-next").onclick = function(){ i = Math.min(steps().length - 1, i + 1); draw(); };
  document.getElementById("cr-prev").onclick = function(){ i = Math.max(0, i - 1); draw(); };
  document.getElementById("cr-end").onclick = function(){ i = steps().length - 1; draw(); };
  document.getElementById("cr-reset").onclick = function(){ i = 0; draw(); };
  box.onchange = function(){ i = Math.min(i, steps().length - 1); draw(); };
  draw();
})();
