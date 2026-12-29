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
  document.addEventListener("mousedown", (e) => { if (e.target.closest && e.target.closest(".sendbtn, .attachbtn, .thumbx")) e.preventDefault(); });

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
      if ((t.value.trim() || hasPhotos(t.form)) && t.form) t.form.requestSubmit();
    }
  });

  // ---- photos: pick or paste, shrink in the browser (JPEG, long edge 1280px), keep as data URLs in the hidden "imgs" field
  let photos = [];
  const form = () => document.querySelector("form.chatform[data-chat]");
  const hasPhotos = (f) => !!(f && f.querySelector("input[name=imgs]") && f.querySelector("input[name=imgs]").value);
  const setPhotos = (list) => {
    photos = list.slice(0, 3);
    const f = form();
    if (!f) return;
    const hid = f.querySelector("input[name=imgs]");
    const row = f.querySelector(".attachrow");
    if (!hid || !row) return;
    hid.value = photos.map((p) => p.url).join("|");
    row.hidden = !photos.length;
    row.textContent = "";
    photos.forEach((p, i) => {
      const w = document.createElement("span"); w.className = "thumb";
      const im = document.createElement("img"); im.src = p.url; im.alt = "Photo " + (i + 1);
      const x = document.createElement("button"); x.type = "button"; x.className = "thumbx"; x.setAttribute("aria-label", "Remove photo " + (i + 1)); x.textContent = "×";
      x.addEventListener("click", () => setPhotos(photos.filter((_, k) => k !== i)));
      w.append(im, x); row.append(w);
    });
    const ta = box(f);
    if (ta) ta.required = !photos.length;
    const c = f.querySelector(".composer"); if (c) c.classList.toggle("hasimg", !!photos.length);
  };
  const shrink = async (file) => {
    let src;
    try { src = await createImageBitmap(file); }
    catch (_) {
      src = await new Promise((ok, no) => { const im = new Image(); im.onload = () => ok(im); im.onerror = no; im.src = URL.createObjectURL(file); });
    }
    const w0 = src.width || src.naturalWidth, h0 = src.height || src.naturalHeight;
    let edge = 1280, q = 0.8, out = "";
    for (let tries = 0; tries < 6; tries++) {
      const k = Math.min(1, edge / Math.max(w0, h0));
      const c = document.createElement("canvas");
      c.width = Math.max(1, Math.round(w0 * k)); c.height = Math.max(1, Math.round(h0 * k));
      const g = c.getContext("2d"); g.fillStyle = "#fff"; g.fillRect(0, 0, c.width, c.height); g.drawImage(src, 0, 0, c.width, c.height);
      out = c.toDataURL("image/jpeg", q);
      if (out.length <= 420000) break; // three photos together stay well under the 2 MB form limit
      if (q > 0.5) q -= 0.1; else edge = Math.round(edge * 0.8);
    }
    if (src.close) src.close();
    return out;
  };
  const addFiles = async (files) => {
    const imgs = [...files].filter((f) => f.type.startsWith("image/")).slice(0, 3 - photos.length);
    for (const f of imgs) {
      try { const url = await shrink(f); if (url.length <= 460000) setPhotos([...photos, { url }]); } catch (_) {}
    }
  };
  document.addEventListener("click", (e) => {
    if (e.target.closest && e.target.closest(".attachbtn")) { const i = document.getElementById("chatfile"); if (i) i.click(); }
  });
  document.addEventListener("change", (e) => {
    if (e.target.id === "chatfile") { addFiles(e.target.files).then(() => { e.target.value = ""; }); }
  });
  document.addEventListener("paste", (e) => {
    if (!(e.target.matches && e.target.matches("textarea.chatinput")) || !document.getElementById("chatfile")) return;
    const files = [...(e.clipboardData ? e.clipboardData.files : [])].filter((f) => f.type.startsWith("image/"));
    if (files.length) { e.preventDefault(); addFiles(files); }
  });

  document.addEventListener("submit", (e) => {
    const f = e.target;
    if (!f.matches || !f.matches("form.chatform[data-chat]")) return;
    const inp = box(f);
    const text = (inp && inp.value.trim()) || "";
    const m = msgs();
    const shots = photos.map((p) => p.url);
    if ((!text && !shots.length) || !m) return;
    f.dataset.last = text;
    f.dataset.lastPhotos = JSON.stringify(shots);
    // after Datastar has read the form
    setTimeout(() => {
      inp.value = "";
      grow(inp);
      const u = document.createElement("div");
      u.className = "bubble user pending";
      shots.forEach((src) => { const a = document.createElement("a"); a.className = "shot"; const im = document.createElement("img"); im.src = src; im.alt = "Attached photo"; a.append(im); u.append(a); });
      if (text) u.append(document.createTextNode(text));
      setPhotos([]);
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
      try { const back = JSON.parse(el.dataset.lastPhotos || "[]"); if (back.length && !photos.length) setPhotos(back.map((url) => ({ url }))); } catch (_) {}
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
