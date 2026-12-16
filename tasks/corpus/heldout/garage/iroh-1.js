
(function () {
  var gen = document.getElementById("gen");
  if (!gen) return;
  var B32 = "abcdefghijklmnopqrstuvwxyz234567";
  function base32(bytes) {
    var out = "", bits = 0, val = 0;
    for (var i = 0; i < bytes.length; i++) {
      val = (val << 8) | bytes[i]; bits += 8;
      while (bits >= 5) { out += B32[(val >>> (bits - 5)) & 31]; bits -= 5; }
    }
    if (bits > 0) out += B32[(val << (5 - bits)) & 31];
    return out;
  }
  function hex(bytes) {
    return Array.prototype.map.call(bytes, function (b) { return ("0" + b.toString(16)).slice(-2); }).join("");
  }
  gen.addEventListener("click", async function () {
    var pub, mode;
    try {
      var kp = await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"]);
      pub = new Uint8Array(await crypto.subtle.exportKey("raw", kp.publicKey));
      mode = "real ed25519 keypair, via Web Crypto";
    } catch (e) {
      pub = crypto.getRandomValues(new Uint8Array(32));
      mode = "256-bit random identity (no Web Crypto ed25519 here, so this shows the shape)";
    }
    document.getElementById("b32").textContent = base32(pub);
    document.getElementById("hex").textContent = hex(pub);
    document.getElementById("genmode").textContent = mode;
    document.getElementById("out").classList.add("on");
  });
  var copy = document.getElementById("copy");
  // a live region outside the button, in the DOM before any copy: the button's
  // own text change alone isn't reliably announced
  var live = document.createElement("span");
  live.setAttribute("role", "status");
  Object.assign(live.style, { position: "absolute", width: "1px", height: "1px", overflow: "hidden", clipPath: "inset(50%)", whiteSpace: "nowrap" });
  if (copy) copy.after(live);
  if (copy) copy.addEventListener("click", function () {
    var t = document.getElementById("b32").textContent;
    var say = function (msg) { live.textContent = live.textContent === msg ? msg + "\u00A0" : msg; copy.textContent = msg; setTimeout(function () { copy.textContent = "copy NodeId"; }, 1200); };
    if (!navigator.clipboard) return say("copy failed");
    navigator.clipboard.writeText(t).then(function () { say("copied"); }, function () { say("copy failed"); });
  });
})();
