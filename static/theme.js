// Theme switcher: stored per device in a cookie, applied before first paint (see the inline script in <head>).
(function () {
  var NAMES = ["classic", "aurora", "paper", "orbit", "pearl", "cockpit"];
  var BAR = { classic: null, aurora: "#060816", paper: "#EFEBE4", orbit: "#000000", pearl: "#B8A2FF", cockpit: "#0A0F10" };
  function apply(t) {
    if (NAMES.indexOf(t) < 0) t = "classic";
    document.documentElement.setAttribute("data-theme", t);
    document.cookie = "theme=" + t + ";path=/;max-age=31536000;samesite=lax";
    document.querySelectorAll("[data-theme-set]").forEach(function (b) {
      b.setAttribute("aria-pressed", b.getAttribute("data-theme-set") === t ? "true" : "false");
    });
    var metas = document.querySelectorAll('meta[name="theme-color"]');
    metas.forEach(function (m) {
      if (!m.dataset.orig) m.dataset.orig = m.getAttribute("content");
      m.setAttribute("content", BAR[t] || m.dataset.orig);
    });
  }
  document.addEventListener("click", function (e) {
    var b = e.target.closest && e.target.closest("[data-theme-set]");
    if (b) apply(b.getAttribute("data-theme-set"));
  });
  apply(document.documentElement.getAttribute("data-theme") || "classic");
})();
