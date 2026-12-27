//! Web push without a push crate: VAPID (RFC 8292) + message encryption (RFC 8291, aes128gcm).
//! The VAPID private key is stored AES-256-GCM encrypted in the `secret` table like every other secret.
use aes_gcm::{aead::{Aead, KeyInit}, Aes128Gcm, Nonce};
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use hkdf::Hkdf;
use p256::{
    ecdh::EphemeralSecret,
    ecdsa::{signature::Signer, Signature, SigningKey},
    elliptic_curve::sec1::ToEncodedPoint,
    PublicKey,
};
use sha2::Sha256;

pub struct Vapid(SigningKey);

impl Vapid {
    pub fn generate() -> Self {
        Self(SigningKey::random(&mut p256::elliptic_curve::rand_core::OsRng))
    }
    pub fn from_b64(s: &str) -> Result<Self> {
        let raw = B64.decode(s.trim()).context("bad vapid key")?;
        Ok(Self(SigningKey::from_slice(&raw).map_err(|_| anyhow::anyhow!("bad vapid key"))?))
    }
    pub fn private_b64(&self) -> String {
        B64.encode(self.0.to_bytes())
    }
    /// Uncompressed public point, base64url: what the browser's `applicationServerKey` wants.
    pub fn public_b64(&self) -> String {
        B64.encode(self.0.verifying_key().to_encoded_point(false).as_bytes())
    }
    fn jwt(&self, audience: &str, subject: &str) -> String {
        let exp = chrono::Utc::now().timestamp() + 12 * 3600;
        let head = B64.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = B64.encode(serde_json::json!({"aud": audience, "exp": exp, "sub": subject}).to_string());
        let msg = format!("{head}.{claims}");
        let sig: Signature = self.0.sign(msg.as_bytes());
        format!("{msg}.{}", B64.encode(sig.to_bytes()))
    }
}

/// Encrypt `payload` for a browser subscription (RFC 8291). Returns the full request body.
pub fn encrypt(payload: &[u8], p256dh_b64: &str, auth_b64: &str) -> Result<Vec<u8>> {
    if payload.len() > 3800 { bail!("payload too large"); }
    let ua_pub_raw = B64.decode(p256dh_b64).context("bad p256dh")?;
    let auth = B64.decode(auth_b64).context("bad auth")?;
    if auth.len() != 16 { bail!("bad auth secret"); }
    let ua_pub = PublicKey::from_sec1_bytes(&ua_pub_raw).map_err(|_| anyhow::anyhow!("bad p256dh"))?;
    let eph = EphemeralSecret::random(&mut p256::elliptic_curve::rand_core::OsRng);
    let eph_pub = eph.public_key().to_encoded_point(false);
    let shared = eph.diffie_hellman(&ua_pub);

    let mut key_info = b"WebPush: info\0".to_vec();
    key_info.extend_from_slice(&ua_pub_raw);
    key_info.extend_from_slice(eph_pub.as_bytes());
    let mut ikm = [0u8; 32];
    Hkdf::<Sha256>::new(Some(&auth), shared.raw_secret_bytes()).expand(&key_info, &mut ikm).map_err(|_| anyhow::anyhow!("hkdf"))?;

    let mut salt = [0u8; 16];
    getrandom::getrandom(&mut salt).map_err(|e| anyhow::anyhow!("rng: {e}"))?;
    let hk = Hkdf::<Sha256>::new(Some(&salt), &ikm);
    let (mut cek, mut nonce) = ([0u8; 16], [0u8; 12]);
    hk.expand(b"Content-Encoding: aes128gcm\0", &mut cek).map_err(|_| anyhow::anyhow!("hkdf"))?;
    hk.expand(b"Content-Encoding: nonce\0", &mut nonce).map_err(|_| anyhow::anyhow!("hkdf"))?;

    let mut plain = payload.to_vec();
    plain.push(2); // last-record delimiter
    let ct = Aes128Gcm::new_from_slice(&cek).unwrap().encrypt(Nonce::from_slice(&nonce), plain.as_ref()).map_err(|_| anyhow::anyhow!("encrypt"))?;

    let mut body = Vec::with_capacity(86 + ct.len());
    body.extend_from_slice(&salt);
    body.extend_from_slice(&4096u32.to_be_bytes());
    body.push(65);
    body.extend_from_slice(eph_pub.as_bytes());
    body.extend_from_slice(&ct);
    Ok(body)
}

/// Endpoints must be https (plain http only for loopback tests when PUSH_ALLOW_LOOPBACK=1).
pub fn endpoint_ok(endpoint: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(endpoint) else { return false };
    if endpoint.len() > 1000 { return false; }
    match u.scheme() {
        "https" => true,
        "http" => std::env::var("PUSH_ALLOW_LOOPBACK").as_deref() == Ok("1") && matches!(u.host_str(), Some("127.0.0.1") | Some("localhost")),
        _ => false,
    }
}

pub enum Outcome { Sent, Gone, Failed(String) }

pub async fn send(http: &reqwest::Client, v: &Vapid, endpoint: &str, p256dh: &str, auth: &str, payload: &[u8]) -> Outcome {
    if !endpoint_ok(endpoint) { return Outcome::Gone; }
    let body = match encrypt(payload, p256dh, auth) { Ok(b) => b, Err(e) => return Outcome::Failed(format!("{e:#}")) };
    let u = reqwest::Url::parse(endpoint).unwrap();
    let port = u.port().map(|p| format!(":{p}")).unwrap_or_default();
    let aud = format!("{}://{}{}", u.scheme(), u.host_str().unwrap_or(""), port);
    let jwt = v.jwt(&aud, "mailto:coach@localhost.invalid");
    let res = http.post(endpoint)
        .header("Authorization", format!("vapid t={jwt}, k={}", v.public_b64()))
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .header("TTL", "86400")
        .body(body)
        .timeout(std::time::Duration::from_secs(15))
        .send().await;
    match res {
        Ok(r) if r.status().is_success() => Outcome::Sent,
        Ok(r) if r.status() == 404 || r.status() == 410 => Outcome::Gone,
        Ok(r) => Outcome::Failed(format!("push service answered {}", r.status())),
        Err(e) => Outcome::Failed(e.to_string()),
    }
}
