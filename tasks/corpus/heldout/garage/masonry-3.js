
(function () {
  "use strict";
  var sheet = document.getElementById("sheet");

  function esc(s) { return String(s).replace(/[&<>"]/g, function (c) { return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]; }); }

  Promise.all([
    fetch("/images/manifest.json").then(function (r) { return r.ok ? r.json() : null; }).catch(function () { return null; }),
    fetch("/images/metadata.json").then(function (r) { return r.ok ? r.json() : {}; }).catch(function () { return {}; })
  ]).then(function (res) {
    var man = res[0], meta = res[1] || {};
    var photos = (man && man.photos) || [];
    if (!photos.length) { sheet.innerHTML = '<p class="empty">No photos in the manifest right now.</p>'; return; }
    // shuffle, take up to 40 for a full-but-light sheet
    for (var i = photos.length - 1; i > 0; i--) { var j = (Math.random() * (i + 1)) | 0; var t = photos[i]; photos[i] = photos[j]; photos[j] = t; }
    photos = photos.slice(0, 40);

    var html = photos.map(function (p) {
      var m = meta[p.stem] || {};
      var ar = (m.width && m.height) ? (m.width + " / " + m.height) : "1";
      var abs = function (u) { return u && u.charAt(0) === "/" ? u : "/images/" + u; };
      var avif = abs(p.thumb_avif || (p.stem + ".avif"));
      var jpg = abs(p.thumb_jpg || (p.stem + ".jpg"));
      var full = "/images/full/" + encodeURI(p.full || (p.stem + ".jpg"));
      return '<a class="tile" href="' + esc(full) + '" style="--ar:' + esc(ar) + '" title="' + esc(p.stem) + '">' +
        '<picture><source type="image/avif" srcset="' + esc(avif) + '">' +
        '<img src="' + esc(jpg) + '" alt="' + esc(p.stem) + '" loading="lazy" decoding="async"></picture></a>';
    }).join("");
    sheet.innerHTML = html;
  });
})();
