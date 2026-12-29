// Installed app (PWA): when the server has a newer version, offer a "Refresh" button.
// The server puts a build id in /sw.js, so a new release or edit makes the browser fetch a new service worker.
(() => {
  if (!("serviceWorker" in navigator)) return;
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
  navigator.serviceWorker.register("/sw.js").then((reg) => {
    watch(reg);
    const check = () => reg.update().catch(() => {});
    document.addEventListener("visibilitychange", () => { if (document.visibilityState === "visible") check(); });
    setInterval(check, 30 * 60 * 1000);
  }).catch(() => {});
})();
