// Service worker: offline fallback for pages, and web push. No caching of data or HTML beyond the offline page.
const OFFLINE = "/static/offline.html";
self.addEventListener("install", (e) => { e.waitUntil(caches.open("shell-v1").then((c) => c.addAll([OFFLINE, "/static/app.css", "/static/themes.css"]))); self.skipWaiting(); });
self.addEventListener("activate", (e) => { e.waitUntil(self.clients.claim()); });
self.addEventListener("fetch", (e) => {
  if (e.request.mode === "navigate") e.respondWith(fetch(e.request).catch(() => caches.match(OFFLINE)));
});
self.addEventListener("push", (e) => {
  let d = {}; try { d = e.data ? e.data.json() : {}; } catch (_) {}
  e.waitUntil(self.registration.showNotification(d.title || "Coach", { body: d.body || "", data: { href: d.href || "/" }, icon: "/static/icon-192.png", badge: "/static/icon-192.png" }));
});
self.addEventListener("notificationclick", (e) => {
  e.notification.close();
  const href = (e.notification.data && e.notification.data.href) || "/";
  e.waitUntil(self.clients.matchAll({ type: "window" }).then((ws) => { for (const w of ws) { if ("focus" in w) { w.navigate(href); return w.focus(); } } return self.clients.openWindow(href); }));
});
