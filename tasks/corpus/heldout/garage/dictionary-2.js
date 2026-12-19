
(function(){
  // Fetch this page a second time and compare the two transfers. The navigation
  // is destination "document", which the family dictionary matches; fetch() is
  // destination "empty", which it never does. Same bytes, so any difference in
  // encodedBodySize is the dictionary at work.
  var out = document.getElementById("dd-demo");
  if (!out || !window.performance || !performance.getEntriesByType) return;
  // Grouped by hand: the first Intl call in a renderer process loads ICU data,
  // about 10 ms of the first page of a visit (gotcha 92). Integers only.
  var fmt = function(x){ return String(x).replace(/\B(?=(\d{3})+$)/g, ",") + " B"; };
  var line = function(label, e){ return "<p>" + label + ": <span class=\"n\">" + fmt(e.encodedBodySize) + "</span> on the wire for " + fmt(e.decodedBodySize) + " of HTML</p>"; };
  function run(){
    var nav = performance.getEntriesByType("navigation")[0];
    if (!nav || !nav.decodedBodySize) { out.textContent = "This browser doesn't report response sizes for the page, so the test can't compare transfers."; return; }
    if (!nav.encodedBodySize) { out.textContent = "This page loaded from your browser's cache, so 0 bytes crossed the wire. Reload to measure it."; return; }
    fetch(location.pathname, { cache: "no-store" }).then(function(r){ return r.arrayBuffer(); }).then(function(){
      var mine = performance.getEntriesByType("resource").filter(function(e){ return e.initiatorType === "fetch" && new URL(e.name).pathname === location.pathname; }).pop();
      if (!mine || !mine.encodedBodySize) { out.textContent = "The second request didn't report its size, so the test can't compare transfers."; return; }
      var gap = mine.encodedBodySize - nav.encodedBodySize;
      var verdict = gap > 200
        ? "Your browser held the dictionary, and it saved " + fmt(gap) + " (" + Math.round(100 * gap / mine.encodedBodySize) + "%) on this page."
        : "Both copies arrived about the same size, so your browser sent no dictionary this time. That happens in browsers without compression dictionaries, or on a first visit before the browser loads the dictionary while idle. Open another page here, come back, and reload.";
      out.innerHTML = line("As the document", nav) + line("As a fetch()", mine) + "<p>" + verdict + "</p>";
    }).catch(function(){ out.textContent = "The second request failed, so the test can't compare transfers."; });
  }
  if (document.readyState === "complete") setTimeout(run, 0); else addEventListener("load", function(){ setTimeout(run, 0); });
})();
