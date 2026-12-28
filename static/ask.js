// "Ask your coach": suggestion chips and a filtered dropdown. Without JS the box is a plain form.
(() => {
  const form = document.getElementById("askform");
  if (!form) return;
  const input = document.getElementById("askq");
  const list = document.getElementById("asklist");
  const items = [...list.querySelectorAll(".sg")];
  let cur = -1;
  const send = (q) => { input.value = q; form.requestSubmit(); };
  const open = (on) => { list.hidden = !on; input.setAttribute("aria-expanded", on ? "true" : "false"); if (!on) cur = -1; };
  const mark = (el, q) => {
    const span = el.firstElementChild, text = el.dataset.q, i = q ? text.toLowerCase().indexOf(q.toLowerCase()) : -1;
    span.textContent = "";
    if (i < 0) { span.textContent = text; return; }
    const m = document.createElement("mark");
    m.textContent = text.slice(i, i + q.length);
    span.append(text.slice(0, i), m, text.slice(i + q.length));
  };
  const visible = () => items.filter((el) => !el.hidden);
  const filter = () => {
    const q = input.value.trim();
    items.forEach((el) => { el.hidden = q && !el.dataset.q.toLowerCase().includes(q.toLowerCase()); el.classList.remove("on"); mark(el, q); });
    cur = -1;
    open(visible().length > 0);
  };
  input.addEventListener("focus", filter);
  input.addEventListener("input", filter);
  input.addEventListener("keydown", (e) => {
    const v = visible();
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      if (!v.length) return;
      e.preventDefault(); open(true);
      cur = (cur + (e.key === "ArrowDown" ? 1 : -1) + v.length) % v.length;
      v.forEach((el, i) => el.classList.toggle("on", i === cur));
      v[cur].scrollIntoView({ block: "nearest" });
    } else if (e.key === "Enter" && cur >= 0 && v[cur]) { e.preventDefault(); send(v[cur].dataset.q); }
    else if (e.key === "Escape") open(false);
  });
  items.forEach((el) => el.addEventListener("mousedown", (e) => { e.preventDefault(); send(el.dataset.q); }));
  items.forEach((el) => el.addEventListener("click", () => send(el.dataset.q)));
  document.querySelectorAll("[data-ask]").forEach((b) => b.addEventListener("click", () => send(b.dataset.ask)));
  document.addEventListener("click", (e) => { if (!form.contains(e.target)) open(false); });
})();
