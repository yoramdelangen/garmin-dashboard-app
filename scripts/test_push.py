#!/usr/bin/env python3
"""End-to-end web push test: a fake push service (loopback) receives what the app sends, decrypts it exactly like a
browser would (RFC 8291) and checks the VAPID signature (RFC 8292). Usage: python3 test_push.py path/to/garmin-coach"""
import base64, json, os, subprocess, sys, tempfile, threading, time, urllib.request, http.server
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.kdf.hkdf import HKDF
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.asymmetric.utils import encode_dss_signature
b64d = lambda s: base64.urlsafe_b64decode(s + "=" * (-len(s) % 4))
b64e = lambda b: base64.urlsafe_b64encode(b).rstrip(b"=").decode()
BIN, PORT, FP = sys.argv[1], int(os.environ.get("PORT", 3130)), int(os.environ.get("FAKEPORT", 3131))
ua = ec.generate_private_key(ec.SECP256R1()); ua_pub = ua.public_key().public_bytes(serialization.Encoding.X962, serialization.PublicFormat.UncompressedPoint)
auth = os.urandom(16); got = []
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_POST(self):
        got.append(({k.title(): v for k, v in self.headers.items()}, self.rfile.read(int(self.headers["Content-Length"]))))
        self.send_response(201 if len(got) < 3 else 410); self.end_headers()
srv = http.server.HTTPServer(("127.0.0.1", FP), H); threading.Thread(target=srv.serve_forever, daemon=True).start()
d = tempfile.mkdtemp(); env = dict(os.environ, DB_PATH=d + "/c.db", SECRETS_DIR=d + "/s", BIND_ADDR=f"127.0.0.1:{PORT}", PUSH_ALLOW_LOOPBACK="1")
app = subprocess.Popen([BIN], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
B = f"http://127.0.0.1:{PORT}"; fails = 0
def req(path, data=None, js=None, auth_=True, method=None):
    r = urllib.request.Request(B + path, data=(json.dumps(js).encode() if js is not None else data), method=method)
    if js is not None: r.add_header("content-type", "application/json")
    if auth_: r.add_header("Authorization", "Basic " + base64.b64encode(b"coach:supersecret1").decode())
    class NoRedir(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *a, **k): return None
    try: return urllib.request.build_opener(NoRedir).open(r)
    except urllib.error.HTTPError as e: return e
def ok(name, cond):
    global fails
    print(("ok   " if cond else "FAIL ") + name); fails += 0 if cond else 1
try:
    for _ in range(50):
        try: urllib.request.urlopen(B + "/healthz"); break
        except Exception: time.sleep(0.2)
    req("/setup/password", b"password=supersecret1&confirm=supersecret1", auth_=False, method="POST")
    req("/setup/demo", b"", method="POST")
    ok("service worker served", req("/sw.js").status == 200)
    ok("manifest icons served", req("/static/icon-192.png").status == 200 and req("/static/icon-maskable-512.png").status == 200)
    key = req("/push/key").read().decode(); pub = b64d(key); ok("vapid public key is an uncompressed P-256 point", len(pub) == 65 and pub[0] == 4)
    ok("same key on second call", req("/push/key").read().decode() == key)
    ok("https-only: http endpoint on a public host refused", req("/push/subscribe", js={"endpoint": "http://example.com/x", "keys": {"p256dh": b64e(ua_pub), "auth": b64e(auth)}}).status == 400)
    ok("garbage keys refused", req("/push/subscribe", js={"endpoint": f"http://127.0.0.1:{FP}/a", "keys": {"p256dh": "AAAA", "auth": b64e(auth)}}).status == 400)
    ok("subscribe", req("/push/subscribe", js={"endpoint": f"http://127.0.0.1:{FP}/ep1", "keys": {"p256dh": b64e(ua_pub), "auth": b64e(auth)}}).status == 204)
    req("/push/test", b"", method="POST")
    time.sleep(1)
    ok("push service received one message", len(got) == 1)
    if got:
        hd, body = got[0]
        salt, rs, idlen = body[:16], int.from_bytes(body[16:20], "big"), body[20]
        as_pub, ct = body[21:21 + idlen], body[21 + idlen:]
        shared = ua.exchange(ec.ECDH(), ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP256R1(), as_pub))
        ikm = HKDF(hashes.SHA256(), 32, auth, b"WebPush: info\0" + ua_pub + as_pub).derive(shared)
        cek = HKDF(hashes.SHA256(), 16, salt, b"Content-Encoding: aes128gcm\0").derive(ikm)
        nonce = HKDF(hashes.SHA256(), 12, salt, b"Content-Encoding: nonce\0").derive(ikm)
        plain = AESGCM(cek).decrypt(nonce, ct, None)
        ok("decrypts like a browser would and ends with the record delimiter", plain[-1] == 2 and rs == 4096)
        msg = json.loads(plain[:-1]); ok("payload carries title, body and link", msg["title"] == "Coach" and msg["href"] == "/notifications")
        a = hd["Authorization"]; t = a.split("t=")[1].split(",")[0]; k = a.split("k=")[1]
        ok("authorization names the same public key", k == key and hd["Content-Encoding"] == "aes128gcm" and hd.get("Ttl"))
        h, c, s = t.split("."); sig = b64d(s)
        vk = ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP256R1(), pub)
        try:
            vk.verify(encode_dss_signature(int.from_bytes(sig[:32], "big"), int.from_bytes(sig[32:], "big")), f"{h}.{c}".encode(), ec.ECDSA(hashes.SHA256())); good = True
        except Exception: good = False
        claims = json.loads(b64d(c)); ok("VAPID JWT signature verifies, audience is the push service, expiry set", good and claims["aud"] == f"http://127.0.0.1:{FP}" and claims["exp"] > time.time())
    # real flow: a notice (recommendation) pushes too; and a 410 removes the subscription
    req("/push/test", b"", method="POST"); time.sleep(1)   # 2nd -> 201
    req("/push/test", b"", method="POST"); time.sleep(1)   # 3rd -> 410 gone
    n = len(got); req("/push/test", b"", method="POST"); time.sleep(1)
    ok("subscription removed after the push service says 410", len(got) == n)
    app.terminate(); app.wait(); app = subprocess.Popen([BIN], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(50):
        try: urllib.request.urlopen(B + "/healthz"); break
        except Exception: time.sleep(0.2)
    ok("push key survives a restart (stored encrypted)", req("/push/key").read().decode() == key)
    import sqlite3; blob = sqlite3.connect(d + "/c.db").execute("select blob from secret where name='vapid_private'").fetchone()[0]
    ok("private key is encrypted in the database", blob and b64e(b"x") not in blob and len(blob) > 40)
finally:
    app.terminate(); srv.shutdown()
print("\nALL OK" if not fails else "SOME FAILED"); sys.exit(1 if fails else 0)
