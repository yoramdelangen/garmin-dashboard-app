// Turn web push on/off for this device (the only JavaScript besides Datastar; browsers require it).
(async () => {
  const btn = document.getElementById("pushbtn"), state = document.getElementById("pushstate");
  if (!btn) return;
  if (!("serviceWorker" in navigator) || !("PushManager" in window)) { state.textContent = "This browser can't receive push notifications."; return; }
  const reg = await navigator.serviceWorker.register("/sw.js");
  const show = async () => {
    const sub = await reg.pushManager.getSubscription();
    btn.style.display = ""; btn.textContent = sub ? "Turn off for this device" : "Turn on for this device";
    if (sub) state.textContent = "On for this device.";
  };
  const b64 = (s) => Uint8Array.from(atob(s.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
  btn.addEventListener("click", async () => {
    const sub = await reg.pushManager.getSubscription();
    if (sub) { await fetch("/push/unsubscribe", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ endpoint: sub.endpoint }) }); await sub.unsubscribe(); state.textContent = "Off."; return show(); }
    if ((await Notification.requestPermission()) !== "granted") { state.textContent = "Permission was not given."; return; }
    const key = await (await fetch("/push/key")).text();
    const s = await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: b64(key) });
    const r = await fetch("/push/subscribe", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(s.toJSON()) });
    state.textContent = r.ok ? "On for this device." : "Could not save the subscription.";
    show();
  });
  show();
})();
