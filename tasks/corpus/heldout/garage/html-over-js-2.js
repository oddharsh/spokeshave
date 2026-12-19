
(function(){
  var data={
    paint:{title:"Make the first frame honest",copy:"Keep the desktop and window geometry in the document, preload the shared Luna sheet, and defer the shell behavior. The browser paints the identity before JavaScript has had a chance to help.",rounds:"4",evidence:"0.00",handoff:"trace",meter:"74",state:"CHECK 01 · FIRST PAINT"},
    bytes:{title:"Give every byte a stable home",copy:"Hash the thumbnails, let static assets answer at the edge, and use one cacheable Luna sheet. If a byte changes, its URL or cache key should tell the truth.",rounds:"3",evidence:"35 KB",handoff:"budget",meter:"88",state:"CHECK 02 · BYTES"},
    ship:{title:"Prove the fast build shipped",copy:"Run the invariant tripwires, minify only the earned shell assets, keep the readable twins, and curl the routes. A green deploy is a claim with evidence attached.",rounds:"44",evidence:"64.74 KB",handoff:"oracle",meter:"96",state:"CHECK 03 · SHIP"}
  };
  var title=document.getElementById("j-mode-title"),copy=document.getElementById("j-mode-copy"),rounds=document.getElementById("j-rounds"),evidence=document.getElementById("j-evidence"),handoff=document.getElementById("j-handoff"),meter=document.getElementById("j-mode-meter"),state=document.getElementById("j-bench-state");
  document.querySelectorAll("[data-mode]").forEach(function(btn){btn.addEventListener("click",function(){var d=data[btn.dataset.mode];document.querySelectorAll("[data-mode]").forEach(function(b){b.setAttribute("aria-pressed",b===btn?"true":"false")});title.textContent=d.title;copy.textContent=d.copy;rounds.textContent=d.rounds;evidence.textContent=d.evidence;handoff.textContent=d.handoff;meter.style.width=d.meter+"%";state.textContent=d.state})});
}());

