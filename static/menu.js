// Chat list menus: the "..." button opens a small menu per chat; right-click or a long press opens the same menu.
// Forms with data-confirm ask first. No framework; the menu itself is a <details>.
(() => {
  const menus = () => document.querySelectorAll("details.rowmenu[open]");
  const closeAll = (except) => menus().forEach((d) => { if (d !== except) d.removeAttribute("open"); });
  document.addEventListener("click", (e) => {
    const d = e.target.closest && e.target.closest("details.rowmenu");
    closeAll(d || null);
  });
  document.addEventListener("keydown", (e) => { if (e.key === "Escape") closeAll(null); });
  // one open at a time
  document.addEventListener("toggle", (e) => {
    if (e.target.matches && e.target.matches("details.rowmenu") && e.target.open) closeAll(e.target);
  }, true);
  // right click on a chat row
  document.addEventListener("contextmenu", (e) => {
    const row = e.target.closest && e.target.closest(".srow");
    if (!row) return;
    const d = row.querySelector("details.rowmenu");
    if (!d) return;
    e.preventDefault();
    closeAll(d);
    d.setAttribute("open", "");
  });
  // long press on touch screens (about half a second), without opening the chat afterwards
  let timer = null, fired = false, sx = 0, sy = 0;
  const cancel = () => { clearTimeout(timer); timer = null; };
  document.addEventListener("touchstart", (e) => {
    const row = e.target.closest && e.target.closest(".srow");
    if (!row || e.target.closest("details.rowmenu") || e.touches.length !== 1) return;
    fired = false; sx = e.touches[0].clientX; sy = e.touches[0].clientY;
    timer = setTimeout(() => {
      const d = row.querySelector("details.rowmenu");
      if (d) { fired = true; closeAll(d); d.setAttribute("open", ""); if (navigator.vibrate) navigator.vibrate(10); }
    }, 500);
  }, { passive: true });
  document.addEventListener("touchmove", (e) => {
    if (timer && e.touches[0] && (Math.abs(e.touches[0].clientX - sx) > 8 || Math.abs(e.touches[0].clientY - sy) > 8)) cancel();
  }, { passive: true });
  document.addEventListener("touchend", cancel);
  document.addEventListener("touchcancel", cancel);
  document.addEventListener("click", (e) => {
    if (fired) { fired = false; if (e.target.closest && e.target.closest(".srow a.smain")) e.preventDefault(); }
  }, true);
  document.addEventListener("submit", (e) => {
    const f = e.target;
    if (f.matches && f.matches("form[data-confirm]") && !window.confirm(f.dataset.confirm)) e.preventDefault();
  });
})();
