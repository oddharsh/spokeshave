
(function(){
  "use strict";
  var set=function(id,t){ var el=document.getElementById(id); if(el) el.textContent=t; };
  var doBtn=document.getElementById("do-btn");
  if(doBtn) doBtn.addEventListener("click", async function(){
    set("do-out","…"); doBtn.disabled=true;
    try{ var r=await fetch("/garage/cf/counter"); var d=await r.json();
      set("do-out", d.ok ? ("you are increment #"+d.count+", atomic, no race") : ("error: "+d.error)); }
    catch(e){ set("do-out","error: "+e); } finally{ doBtn.disabled=false; }
  });
  var STEMS=["XT508165","XT508199","XT507333","XT508940","XT509491","XT508169"];
  var aiBtn=document.getElementById("ai-btn");
  if(aiBtn) aiBtn.addEventListener("click", async function(){
    var s=STEMS[Math.floor(Math.random()*STEMS.length)];
    set("ai-out","running llava on "+s+"… (a few seconds)"); aiBtn.disabled=true;
    try{ var r=await fetch("/garage/cf/caption?img="+s); var d=await r.json();
      set("ai-out", d.ok ? ("\""+d.caption+"\" llava on "+s) : ("error: "+d.error)); }
    catch(e){ set("ai-out","error: "+e); } finally{ aiBtn.disabled=false; }
  });
  var trBtn=document.getElementById("tr-btn");
  if(trBtn) trBtn.addEventListener("click", async function(){
    set("tr-out","tracing a request…"); trBtn.disabled=true;
    var wf=document.getElementById("tr-wf"); wf.innerHTML="";
    try{
      var r=await fetch("/garage/cf/trace?cb="+Date.now()); var d=await r.json();
      if(!d.ok){ set("tr-out","error: "+d.error); return; }
      var t=Math.max(d.total,1);
      var html='<div class="tr-root">handleTrace &middot; '+d.total+'ms total</div>';
      d.spans.forEach(function(s){
        var left=(100*s.start/t).toFixed(1), w=Math.max(2,100*s.dur/t).toFixed(1);
        html+='<div class="tr-row"><div class="tr-name">'+s.name+'</div>'+
          '<div class="tr-track"><div class="tr-bar" style="left:'+left+'%;width:'+w+'%"></div></div>'+
          '<div class="tr-dur">'+s.dur+'ms</div></div>';
      });
      wf.innerHTML=html;
      set("tr-out", d.spans.length+" custom spans · "+(d.available
        ? ("sent to Workers Observability"+(d.traced?" (sampled this hit)":""))
        : "tracing API unavailable on this deploy"));
    }catch(e){ set("tr-out","error: "+e); } finally{ trBtn.disabled=false; }
  });
})();
