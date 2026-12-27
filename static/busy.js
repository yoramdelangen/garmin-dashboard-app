// Loading feedback: a thin bar at the top, and the pressed form/button is disabled with a spinner until the
// answer arrives, so nothing can be sent twice. Covers Datastar requests ("datastar-fetch") and ordinary form posts.
(() => {
  let n = 0;
  const root = document.documentElement;
  const buttons = (el) => (el.matches && el.matches("form") ? [...el.querySelectorAll("button:not([type=button]), .btn")] : [el]);
  const mark = (el, on) => {
    if (!el || !el.setAttribute) return;
    if (el.matches && el.matches("form")) { if (on) el.dataset.busy = "1"; else delete el.dataset.busy; }
    buttons(el).forEach((t) => {
      if (on) { t.setAttribute("aria-busy", "true"); t.disabled = true; }
      else { t.removeAttribute("aria-busy"); t.disabled = false; }
    });
  };
  // A busy form ignores another submit (Enter key, double tap).
  document.addEventListener("submit", (e) => { if (e.target.dataset && e.target.dataset.busy) { e.preventDefault(); e.stopImmediatePropagation(); } }, true);
  document.addEventListener("datastar-fetch", (e) => {
    const { type, el } = e.detail || {};
    if (type === "started") { n++; root.classList.add("loading"); mark(el, true); }
    else if (type === "finished" || type === "error" || type === "retries-failed") {
      n = Math.max(0, n - 1); if (!n) root.classList.remove("loading"); mark(el, false);
    }
  });
  // Ordinary (full page) form posts: disable after the browser has read the form.
  document.addEventListener("submit", (e) => {
    if (e.defaultPrevented) return;
    const f = e.target;
    root.classList.add("loading");
    setTimeout(() => mark(f, true), 0);
  });
  addEventListener("pageshow", () => {
    n = 0; root.classList.remove("loading");
    document.querySelectorAll("[aria-busy]").forEach((x) => { x.removeAttribute("aria-busy"); x.disabled = false; });
    document.querySelectorAll("form[data-busy]").forEach((f) => delete f.dataset.busy);
  });
})();
