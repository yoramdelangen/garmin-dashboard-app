// Chat feel: your message and a typing bubble appear at once, the view stays at the newest message,
// and the answer replaces them when it arrives (the server returns the refreshed list).
(() => {
  const msgs = () => document.getElementById("msgs");
  const down = () => window.scrollTo({ top: document.documentElement.scrollHeight });
  const clearPending = () => document.querySelectorAll("#msgs .pending").forEach((n) => n.remove());
  document.addEventListener("submit", (e) => {
    const f = e.target;
    if (!f.matches || !f.matches("form.chatform[data-chat]")) return;
    const inp = f.querySelector("input[name=q]");
    const text = inp && inp.value.trim();
    const m = msgs();
    if (!text || !m) return;
    f.dataset.last = text;
    // after Datastar has read the form
    setTimeout(() => {
      inp.value = "";
      const u = document.createElement("div");
      u.className = "bubble user pending";
      u.textContent = text;
      const t = document.createElement("div");
      t.className = "bubble assistant typing pending";
      t.setAttribute("aria-label", "The coach is typing");
      t.innerHTML = "<span></span><span></span><span></span>";
      m.append(u, t);
      down();
    }, 0);
  });
  document.addEventListener("datastar-fetch", (e) => {
    const { type, el } = e.detail || {};
    if (!el || !el.matches || !el.matches("form.chatform[data-chat]")) return;
    if (type === "error" || type === "retries-failed") {
      clearPending();
      const inp = el.querySelector("input[name=q]");
      if (inp && !inp.value) inp.value = el.dataset.last || "";
    } else if (type === "finished") {
      setTimeout(() => { down(); const inp = el.querySelector("input[name=q]"); if (inp) inp.focus({ preventScroll: true }); }, 60);
    }
  });
  document.addEventListener("DOMContentLoaded", () => { if (msgs()) down(); });
})();
