

// /garage/hidden-flags: the inventory and the control picker.
//
// FLAGS is the full set of option definitions carrying `hidden: true` in the
// wrangler 4.125.0 bundle, read back with each flag's own describe string. The
// list is complete rather than curated: rows that matter here are marked, and
// the rest stay so the count is honest.
//
// Each demo is built by a script straight after its own markup, so it exists
// before anything below it is laid out. As one script at the end of the page it
// ran after first paint and pushed the essay down: layout shift 0.091 in each
// of 3 loads under 4x CPU throttle (2026-11-10).
(function () {
  var FLAGS = [
    { f: "--experimental-new-config", a: "--x-new-config", g: "config", here: true,
      d: "[experimental] Use cloudflare.config.ts and wrangler.config.ts" },
    { f: "--experimental-cf-build-output", a: "--x-cf-build-output", g: "config", here: true,
      d: "[experimental] Emit a Build Output Specification directory under .cloudflare/output/ (requires --experimental-new-config)" },
    { f: "--experimental-auto-create", a: "--x-auto-create", g: "release", here: true,
      d: "Automatically provision draft bindings with new resources" },
    { f: "--experimental-provision", a: "", g: "release", here: true,
      d: "No description in the definition. Pinned off here alongside auto-create, because no deploy path on this account may create resources." },
    { f: "--max-versions", a: "", g: "release", here: true,
      d: "Maximum allowed versions to select. Defaults to 2, and its own comment says the limit is server side." },
    { f: "--experimental-deploy-helpers", a: "--x-deploy-helpers", g: "release", here: false,
      d: "Experimental: Gates refactored deploy/upload path" },
    { f: "--experimental-include-runtime", a: "--x-include-runtime", g: "types", here: false,
      d: "The path of the generated runtime types file" },
    { f: "--enable-containers", a: "", g: "containers", here: false,
      d: "Whether to build and enable containers during development" },
    { f: "--config-file", a: "-F", g: "containers", here: false,
      d: "Sets ssh -F: specify an alternative per-user ssh configuration file" },
    { f: "--identity-file", a: "-i", g: "containers", here: false,
      d: "Sets ssh -i: select a file from which the identity for public key authentication is read" },
    { f: "--escape-char", a: "", g: "containers", here: false,
      d: "Sets ssh -e: set the escape character for sessions with a pty" },
    { f: "--log-file", a: "", g: "containers", here: false,
      d: "Sets ssh -E: append debug logs to log_file instead of standard error" },
    { f: "--mac-spec", a: "", g: "containers", here: false,
      d: "Sets ssh -m: a comma separated list of message authentication code algorithms, in order of preference" },
    { f: "--delegate-c3", a: "--c3", g: "setup", here: false, d: "Delegate to Create Cloudflare CLI (C3)" },
    { f: "--install-wrangler", a: "", g: "setup", here: false, d: "Install Wrangler during project setup" },
    { f: "--completion-message", a: "", g: "setup", here: false,
      d: "Display a message with deployment details after wrangler setup is complete" },
    { f: "--node-compat", a: "", g: "legacy", here: false, d: "Enable Node.js compatibility" },
    { f: "--site-include", a: "", g: "legacy", here: false,
      d: "Workers Sites: gitignore style patterns; only matched items will be uploaded" },
    { f: "--site-exclude", a: "", g: "legacy", here: false,
      d: "Workers Sites: gitignore style patterns; matched items are skipped" },
  ];

  var GROUPS = [
    { k: "all", label: "all 19" },
    { k: "here", label: "touches this site" },
    { k: "release", label: "release path" },
    { k: "config", label: "config" },
    { k: "containers", label: "containers" },
    { k: "setup", label: "setup" },
    { k: "legacy", label: "legacy" },
    { k: "types", label: "types" },
  ];

  var filters = document.getElementById("j-hf-filters");
  var table = document.getElementById("j-hf-table");
  var count = document.getElementById("j-hf-count");
  var active = "all";

  function matches(row) {
    if (active === "all") return true;
    if (active === "here") return row.here;
    return row.g === active;
  }

  function drawTable() {
    if (!table) return;
    table.textContent = "";
    var head = document.createElement("tr");
    ["flag", "alias", "group", "what it says it does"].forEach(function (h) {
      var th = document.createElement("th");
      th.scope = "col";
      th.textContent = h;
      head.appendChild(th);
    });
    table.createTHead().appendChild(head);
    var tableRows = table.createTBody();
    var shown = 0;
    FLAGS.forEach(function (row) {
      if (!matches(row)) return;
      shown++;
      var tr = document.createElement("tr");
      if (row.here) tr.className = "hf-here";
      var c1 = document.createElement("td");
      var code = document.createElement("code");
      code.textContent = row.f;
      c1.appendChild(code);
      var c2 = document.createElement("td");
      if (row.a) {
        var al = document.createElement("code");
        al.textContent = row.a;
        c2.appendChild(al);
      }
      var c3 = document.createElement("td");
      var tag = document.createElement("span");
      tag.className = "hf-tag";
      tag.textContent = row.g;
      c3.appendChild(tag);
      var c4 = document.createElement("td");
      c4.textContent = row.d;
      [c1, c2, c3, c4].forEach(function (c) { tr.appendChild(c); });
      tableRows.appendChild(tr);
    });
    if (count) {
      count.textContent = shown === FLAGS.length
        ? shown + " hidden flags"
        : shown + " of " + FLAGS.length + " hidden flags";
    }
  }

  if (filters) {
    GROUPS.forEach(function (g) {
      var btn = document.createElement("button");
      btn.type = "button";
      btn.textContent = g.label;
      if (g.k === active) btn.className = "on";
      btn.addEventListener("click", function () {
        active = g.k;
        Array.prototype.forEach.call(filters.children, function (b) { b.classList.toggle("on", b === btn); });
        drawTable();
      });
      filters.appendChild(btn);
    });
  }

  drawTable();
})();

