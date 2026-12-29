// Chat feel. Sending returns at once; the coach's answer arrives over the session's event stream
// (see /session/{id}/events), so your message and a typing bubble show immediately and the view stays at the newest message.
// The message box grows with what you type (up to 6 lines); Enter sends on a keyboard, Shift+Enter adds a line.
(() => {
  const msgs = () => document.getElementById("msgs");
  const down = () => window.scrollTo({ top: document.documentElement.scrollHeight });
  const clearPending = () => document.querySelectorAll("#msgs .pending").forEach((n) => n.remove());
  const box = (f) => f.querySelector("textarea[name=q]");
  const touch = () => window.matchMedia && window.matchMedia("(pointer: coarse)").matches;

  // Phones: while you type, hide the tab bar (it would sit under the keyboard) and keep the newest message above the box.
  const root = document.documentElement;
  const typing = () => !!document.activeElement && document.activeElement.matches && document.activeElement.matches("textarea.chatinput");
  const syncKb = () => { root.classList.toggle("kb", touch() && typing()); };
  document.addEventListener("focusin", (e) => {
    if (!(e.target.matches && e.target.matches("textarea.chatinput"))) return;
    syncKb();
    if (msgs()) { setTimeout(down, 50); setTimeout(down, 350); } // once the keyboard has slid up
  });
  document.addEventListener("focusout", () => setTimeout(syncKb, 60));
  if (window.visualViewport) window.visualViewport.addEventListener("resize", () => { if (typing() && msgs()) down(); });
  // tapping Send must not take the focus away from the box, or the keyboard drops and the layout jumps
  document.addEventListener("mousedown", (e) => { if (e.target.closest && e.target.closest(".sendbtn")) e.preventDefault(); });

  const grow = (t) => {
    t.style.height = "auto"; // CSS max-height caps it at 6 lines, then the box scrolls
    t.style.height = t.scrollHeight + 2 + "px";
  };
  document.addEventListener("input", (e) => {
    if (e.target.matches && e.target.matches("textarea.chatinput")) grow(e.target);
  });
  document.addEventListener("keydown", (e) => {
    const t = e.target;
    if (!t.matches || !t.matches("textarea.chatinput")) return;
    // keyboards: Enter sends. Phones: Enter is a new line and the Send button sends.
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing && !touch()) {
      e.preventDefault();
      if (t.value.trim() && t.form) t.form.requestSubmit();
    }
  });

  document.addEventListener("submit", (e) => {
    const f = e.target;
    if (!f.matches || !f.matches("form.chatform[data-chat]")) return;
    const inp = box(f);
    const text = inp && inp.value.trim();
    const m = msgs();
    if (!text || !m) return;
    f.dataset.last = text;
    // after Datastar has read the form
    setTimeout(() => {
      inp.value = "";
      grow(inp);
      const u = document.createElement("div");
      u.className = "bubble user pending";
      u.textContent = text;
      const t = document.createElement("div");
      t.className = "bubble assistant typing pending";
      t.setAttribute("aria-label", "The coach is typing");
      t.innerHTML = "<i></i><i></i><i></i>";
      m.append(u, t);
      down();
    }, 0);
  });
  document.addEventListener("datastar-fetch", (e) => {
    const { type, el } = e.detail || {};
    if (!el || !el.matches || !el.matches("form.chatform[data-chat]")) return;
    const inp = box(el);
    if (type === "error" || type === "retries-failed") {
      clearPending();
      if (inp && !inp.value) { inp.value = el.dataset.last || ""; grow(inp); }
    } else if (type === "finished") {
      setTimeout(() => { down(); if (inp) inp.focus({ preventScroll: true }); }, 60);
    }
  });
  // when the answer (or its status) arrives over the stream, keep the newest message in view
  new MutationObserver(() => {
    const m = msgs();
    if (!m) return;
    const nearBottom = window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 160;
    if (nearBottom) down();
  }).observe(document.documentElement, { childList: true, subtree: true });
  document.addEventListener("DOMContentLoaded", () => { if (msgs()) down(); });
})();
