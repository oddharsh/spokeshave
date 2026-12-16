
      // Custom Highlight API demo: light two phrases by text, no DOM edits.
      (function () {
        try {
          if (!('highlights' in CSS) || typeof Highlight === 'undefined') return;
          var p = document.getElementById('hl-text');
          if (!p) return;
          var node = p.firstChild; // single text node
          var text = node.textContent;
          var phrases = ['resto-mod', 'retaining its soul'];
          var ranges = [];
          phrases.forEach(function (ph) {
            var i = text.indexOf(ph);
            if (i < 0) return;
            var r = document.createRange();
            r.setStart(node, i); r.setEnd(node, i + ph.length);
            ranges.push(r);
          });
          if (ranges.length) CSS.highlights.set('frontier', new Highlight(...ranges));
        } catch (e) {}
      })();
    