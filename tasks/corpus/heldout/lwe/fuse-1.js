
(function(){
var bank=document.getElementById('fz-bank');
if(!bank)return;
var floorEl=document.getElementById('fz-floor'),ver=document.getElementById('fz-ver'),
    verOut=document.getElementById('fz-verout'),flash=document.getElementById('fz-flash'),
    undo=document.getElementById('fz-undo'),log=document.getElementById('fz-log'),N=12,floor=3;
function draw(){
  while(bank.firstChild)bank.removeChild(bank.firstChild);
  for(var i=0;i<N;i++){
    var c=document.createElement('span');
    c.className='fz-cell'+(i<floor?' on':'');
    c.textContent=i<floor?'1':'0';
    bank.appendChild(c);
  }
  floorEl.textContent=floor;
}
function say(t,k){log.textContent=t;log.className='fz-log'+(k?' '+k:'');}
ver.addEventListener('input',function(){verOut.textContent=ver.value;});
flash.addEventListener('click',function(){
  var v=+ver.value;
  if(v<floor){say('boot rejected. image version '+v+' is below the anti-rollback floor of '+floor+'.','bad');return;}
  var was=floor;floor=v;draw();
  if(was===v){say('booted. version '+v+' matches the floor, so no new fuse was blown.','ok');}
  else{var d=v-was;say('booted. '+d+' more fuse'+(d===1?'':'s')+' blown. the floor is now '+v+'.','ok');}
});
undo.addEventListener('click',function(){
  say('there is no such operation. blowing a fuse adds a one, and nothing in the instruction set turns a one back into a zero.','bad');
});
draw();
})();
