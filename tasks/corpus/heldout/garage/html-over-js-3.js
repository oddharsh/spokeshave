
(function(){
var D=document;
function el(h){var t=D.createElement("template");t.innerHTML=h;return t.content.firstElementChild}
function Dialog(box){
  box.addEventListener("close",function(){box.remove()},{once:true});
  var pressedOutside=false;
  function outside(e){if(e.target!==box)return false;var r=box.getBoundingClientRect();return e.clientX<r.left||e.clientX>r.right||e.clientY<r.top||e.clientY>r.bottom}
  box.addEventListener("pointerdown",function(e){pressedOutside=e.button===0&&outside(e)});
  box.addEventListener("pointercancel",function(){pressedOutside=false});
  box.addEventListener("click",function(e){if(pressedOutside&&outside(e))box.close();pressedOutside=false});
  D.body.appendChild(box);box.showModal();
}
D.getElementById("j-about-btn").addEventListener("click",function(){
  if(D.querySelector(".j-about"))return;
  Dialog(el('<dialog class="np-about j-about" aria-label="About Notepad"><form method="dialog"><div class="np-titlebar"><span class="np-ico"></span><span class="np-title">About Notepad</span><span class="np-controls"><button type="submit" class="close" aria-label="Close">✕</button></span></div><div class="np-about-body"><p><b>Notepad</b>, a resto-mod of the Windows&nbsp;XP app.</p><p>This is a real text field: edit it however you like. Nothing saves, so a reload restores my canonical version. The writing here is always in flux.</p><div class="np-about-btns"><button type="submit" class="xp-button default" autofocus>OK</button></div></div></form></dialog>'));
});
})();
