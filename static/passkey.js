// Passkeys: register one on this device (Settings) or sign in with one (login page).
(function () {
  var enc = function (buf) { var s = ''; new Uint8Array(buf).forEach(function (b) { s += String.fromCharCode(b); }); return btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, ''); };
  var dec = function (str) { str = str.replace(/-/g, '+').replace(/_/g, '/'); while (str.length % 4) str += '='; var b = atob(str), a = new Uint8Array(b.length); for (var i = 0; i < b.length; i++) a[i] = b.charCodeAt(i); return a.buffer; };
  var msg = document.getElementById('pkmsg');
  var say = function (t) { if (msg) msg.textContent = t; };
  var post = function (url, body) {
    return fetch(url, { method: 'POST', credentials: 'same-origin', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body || {}) })
      .then(function (r) { return r.json().catch(function () { return {}; }).then(function (j) { j.status = r.status; return j; }); });
  };
  var supported = !!(window.PublicKeyCredential && navigator.credentials && window.isSecureContext);
  var fail = function (e) { say(e && e.name === 'NotAllowedError' ? 'Cancelled.' : (e && e.message) || 'Something went wrong.'); };

  var login = document.getElementById('pklogin');
  if (login && supported) {
    document.getElementById('pkwrap').hidden = false;
    login.addEventListener('click', function () {
      say('');
      post('/passkey/login/options').then(function (o) {
        if (!o.challenge) throw new Error(o.error || 'Try again.');
        o.challenge = dec(o.challenge);
        return navigator.credentials.get({ publicKey: o });
      }).then(function (c) {
        return post('/passkey/login/verify', {
          id: enc(c.rawId), authenticatorData: enc(c.response.authenticatorData), clientDataJSON: enc(c.response.clientDataJSON),
          signature: enc(c.response.signature), next: login.getAttribute('data-next') || '/'
        });
      }).then(function (r) { if (r.ok) location.assign(r.next || '/'); else say(r.error || 'That passkey was not accepted.'); }).catch(fail);
    });
  }

  var add = document.getElementById('pkaddbtn');
  if (add) {
    if (!supported) { say(window.isSecureContext ? 'This browser does not support passkeys.' : 'Passkeys need an https address (or localhost). Open the app through your https address to add one.'); return; }
    document.getElementById('pkadd').hidden = false;
    say('');
    add.addEventListener('click', function () {
      say('');
      post('/passkey/register/options').then(function (o) {
        if (!o.challenge) throw new Error(o.error || 'Try again.');
        o.challenge = dec(o.challenge); o.user.id = dec(o.user.id);
        (o.excludeCredentials || []).forEach(function (x) { x.id = dec(x.id); });
        return navigator.credentials.create({ publicKey: o });
      }).then(function (c) {
        var pk = c.response.getPublicKey && c.response.getPublicKey();
        if (!pk) throw new Error('This browser cannot hand over the key. Update it, or use another one.');
        return post('/passkey/register/finish', { id: enc(c.rawId), publicKey: enc(pk), clientDataJSON: enc(c.response.clientDataJSON), name: document.getElementById('pkname').value });
      }).then(function (r) { if (r.ok) location.reload(); else say(r.error || 'Could not add it.'); }).catch(fail);
    });
  }
})();
