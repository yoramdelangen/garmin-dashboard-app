// Installed app (PWA): when the server has a newer version, offer a "Refresh" button.
// The server puts a build id in /sw.js, so a new release or edit makes the browser fetch a new service worker.
(() => {
  if (!("serviceWorker" in navigator)) { const b = document.getElementById("updcheck"); if (b) { b.addEventListener("click", () => location.reload()); const e = document.getElementById("updstate"); if (e) e.textContent = "This browser cannot install updates in the background. The button reloads the page."; } return; }
  let reloading = false;
  const bar = (reg) => {
    if (document.getElementById("updatebar")) return;
    const d = document.createElement("div");
    d.id = "updatebar"; d.className = "updatebar"; d.setAttribute("role", "status");
    d.innerHTML = '<span>A new version is ready.</span><button type="button" class="btn">Refresh</button><button type="button" class="btn ghost" aria-label="Later">Later</button>';
    const [go, later] = d.querySelectorAll("button");
    go.addEventListener("click", () => { go.disabled = true; go.textContent = "Updating…"; (reg.waiting || reg.installing) ? (reg.waiting || reg.installing).postMessage("skip") : location.reload(); setTimeout(() => location.reload(), 3000); });
    later.addEventListener("click", () => d.remove());
    document.body.appendChild(d);
  };
  const watch = (reg) => {
    const ready = (w) => { if (navigator.serviceWorker.controller) bar(reg); };
    if (reg.waiting) ready(reg.waiting);
    reg.addEventListener("updatefound", () => {
      const w = reg.installing; if (!w) return;
      w.addEventListener("statechange", () => { if (w.state === "installed") ready(w); });
    });
  };
  navigator.serviceWorker.addEventListener("controllerchange", () => { if (reloading) return; reloading = true; location.reload(); });
  // Settings button: ask the server now and say what we found.
  const btn = document.getElementById("updcheck"), say = (t) => { const e = document.getElementById("updstate"); if (e) e.textContent = t; };
  let found = null;
  const manual = async (reg) => {
    say("Checking…"); btn.disabled = true;
    try {
      await reg.update();
      if (reg.installing) await new Promise((ok) => { const w = reg.installing; const t = setTimeout(ok, 10000); w.addEventListener("statechange", () => { if (w.state === "installed" || w.state === "redundant") { clearTimeout(t); ok(); } }); });
      if (reg.waiting && navigator.serviceWorker.controller) { bar(reg); say("A new version is ready. Tap Refresh at the top of the screen."); }
      else say("You have the latest version.");
    } catch (_) { say("Could not check. Are you online and signed in?"); }
    btn.disabled = false;
  };
  if (btn) {
    found = () => {};
    const note = document.getElementById("updstate");
    btn.addEventListener("click", () => { if (window.__coachReg) manual(window.__coachReg); else say("Updates are not supported in this browser. Reload the page instead."); });
    if (!("serviceWorker" in navigator) && note) note.textContent = "Updates are not supported in this browser.";
  }
  navigator.serviceWorker.register("/sw.js").then((reg) => {
    window.__coachReg = reg;
    watch(reg);
    const check = () => reg.update().catch(() => {});
    document.addEventListener("visibilitychange", () => { if (document.visibilityState === "visible") check(); });
    setInterval(check, 30 * 60 * 1000);
  }).catch(() => {});
})();
