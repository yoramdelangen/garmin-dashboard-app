// Service worker: offline fallback for pages, and web push. No caching of data or HTML beyond the offline page.
// BUILD is put in front of this file by the server: it changes with every release and every edit of /static,
// which is what makes the browser see "a newer version" and offer a refresh (static/update.js).
const OFFLINE = "/static/offline.html";
const CACHE = "shell-" + (typeof BUILD === "string" ? BUILD : "dev");
// No skipWaiting() on install: the page shows a "Refresh" button and sends "skip" when the person taps it.
self.addEventListener("install", (e) => { e.waitUntil(caches.open(CACHE).then((c) => c.addAll([OFFLINE, "/static/app.css", "/static/themes.css"]))); });
self.addEventListener("message", (e) => { if (e.data === "skip") self.skipWaiting(); });
self.addEventListener("activate", (e) => { e.waitUntil(Promise.all([self.clients.claim(), caches.keys().then((ks) => Promise.all(ks.filter((k) => k !== CACHE).map((k) => caches.delete(k))))])); });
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
