
(function(){
  // The checkerboard is BUILT here rather than shipped as an image, so the
  // measurement is of the reader's own browser and cannot be a picture of
  // someone else's result.
  var el = document.getElementById("hl-demo");
  if (el) {
    var N = 256, F = 16, S = N / F;
    var lin = function(c){ var s = c / 255; return s <= 0.04044993 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4); };
    var enc = function(l){ var s = l <= 0.0031308 ? l * 12.92 : 1.055 * Math.pow(l, 1 / 2.4) - 0.055; return Math.round(s * 255); };
    var a = document.createElement("canvas"); a.width = a.height = N;
    var ax = a.getContext("2d", { willReadFrequently: true });
    var im = ax.createImageData(N, N);
    for (var y = 0; y < N; y++) for (var x = 0; x < N; x++) {
      var v = ((x + y) & 1) ? 255 : 0, i = (y * N + x) * 4;
      im.data[i] = im.data[i + 1] = im.data[i + 2] = v; im.data[i + 3] = 255;
    }
    ax.putImageData(im, 0, 0);
    var b = document.createElement("canvas"); b.width = b.height = S;
    var bx = b.getContext("2d", { willReadFrequently: true });
    bx.imageSmoothingEnabled = true; bx.imageSmoothingQuality = "high";
    bx.drawImage(a, 0, 0, S, S);
    var bd = bx.getImageData(0, 0, S, S).data, cs = 0, cn = 0;
    for (var p = 0; p < bd.length; p += 4) { cs += bd[p]; cn++; }
    var canvasMean = cs / cn;
    var ls = 0;
    for (var oy = 0; oy < S; oy++) for (var ox = 0; ox < S; ox++) {
      var sum = 0;
      for (var dy = 0; dy < F; dy++) for (var dx = 0; dx < F; dx++)
        sum += lin(im.data[(((oy * F + dy) * N) + (ox * F + dx)) * 4]);
      ls += enc(sum / (F * F));
    }
    var linMean = ls / (S * S);
    var cell = function(v, label) {
      var g = Math.round(v);
      return '<div class="cell"><span class="sw" style="background:rgb(' + g + ',' + g + ',' + g + ')"></span>' +
             '<span class="n">' + v.toFixed(2) + '</span><br><span class="lbl">' + label + '</span></div>';
    };
    el.innerHTML = cell(canvasMean, "canvas drawImage") + cell(linMean, "averaged over light") +
      '<div class="cell" style="text-align:left;max-width:16em"><span class="lbl">The exact answer is 187.5 (188 after 8-bit rounding). ' +
      'Your browser reports ' + canvasMean.toFixed(2) + ' because canvas averages gamma-encoded sRGB codes.</span></div>';
  }
})();
