//! Passkeys (WebAuthn, ES256) without a WebAuthn crate: the browser hands over the public key
//! (`getPublicKey()`), and a sign-in is one ECDSA signature we check with p256.
//! Needs HTTPS (or localhost): browsers refuse passkeys on plain http.
use super::login;
use crate::state::Shared;
use axum::{
    extract::{Form, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Json,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

// ---- one-time challenges (in memory, 5 minutes, single use)

fn challenges() -> &'static Mutex<HashMap<String, (&'static str, Instant)>> {
    static C: OnceLock<Mutex<HashMap<String, (&'static str, Instant)>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}
fn new_challenge(kind: &'static str) -> Option<String> {
    let mut raw = [0u8; 32];
    getrandom::getrandom(&mut raw).ok()?;
    let c = B64.encode(raw);
    let mut m = challenges().lock().ok()?;
    m.retain(|_, (_, at)| at.elapsed() < Duration::from_secs(300));
    if m.len() > 200 {
        return None;
    }
    m.insert(c.clone(), (kind, Instant::now()));
    Some(c)
}
fn take_challenge(c: &str, kind: &str) -> bool {
    let Ok(mut m) = challenges().lock() else { return false };
    matches!(m.remove(c), Some((k, at)) if k == kind && at.elapsed() < Duration::from_secs(300))
}

/// The origin and relying-party id this request was made to.
pub fn site(h: &HeaderMap) -> (String, String) {
    let host = h
        .get("x-forwarded-host")
        .or_else(|| h.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .unwrap_or("localhost")
        .trim()
        .to_string();
    let https = h.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).is_some_and(|v| v.eq_ignore_ascii_case("https"));
    let rp = host.rsplit_once(':').filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit())).map(|(h, _)| h).unwrap_or(&host).trim_matches(|c| c == '[' || c == ']').to_string();
    (format!("{}://{host}", if https { "https" } else { "http" }), rp)
}

fn dec(s: &str) -> Option<Vec<u8>> {
    B64.decode(s.trim_end_matches('=')).ok()
}
fn err(code: StatusCode, msg: &str) -> Response {
    (code, Json(json!({ "ok": false, "error": msg }))).into_response()
}

#[derive(Deserialize)]
struct ClientData {
    r#type: String,
    challenge: String,
    origin: String,
}
fn check_client_data(raw: &[u8], kind: &str, wanted_type: &str, origin: &str) -> bool {
    let Ok(cd) = serde_json::from_slice::<ClientData>(raw) else { return false };
    cd.r#type == wanted_type && cd.origin == origin && take_challenge(&cd.challenge, kind)
}

/// P-256 public key from a DER SubjectPublicKeyInfo: the key is the last 65 bytes (0x04 || X || Y).
fn key_from_spki(spki: &[u8]) -> Option<VerifyingKey> {
    if spki.len() != 91 {
        return None;
    }
    VerifyingKey::from_sec1_bytes(&spki[26..]).ok()
}

// ---- registration (needs a signed-in session: guarded by the login middleware)

pub async fn register_options(State(st): State<Shared>, headers: HeaderMap) -> Response {
    let (_, rp) = site(&headers);
    let Some(ch) = new_challenge("register") else { return err(StatusCode::TOO_MANY_REQUESTS, "Try again in a moment.") };
    let have: Vec<Value> = st.db.passkey_list().await.unwrap_or_default().iter().filter_map(|p| p["id"].as_str().map(|id| json!({"type": "public-key", "id": id}))).collect();
    Json(json!({
        "challenge": ch,
        "rp": { "name": "Coach", "id": rp },
        "user": { "id": B64.encode(b"coach"), "name": "coach", "displayName": "Coach" },
        "pubKeyCredParams": [{ "type": "public-key", "alg": -7 }],
        "authenticatorSelection": { "residentKey": "required", "userVerification": "preferred" },
        "excludeCredentials": have,
        "attestation": "none",
        "timeout": 60000
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct Register {
    id: String,
    #[serde(rename = "publicKey")]
    public_key: String,
    #[serde(rename = "clientDataJSON")]
    client_data: String,
    name: Option<String>,
}
pub async fn register_finish(State(st): State<Shared>, headers: HeaderMap, Json(r): Json<Register>) -> Response {
    let (origin, _) = site(&headers);
    let (Some(cd), Some(spki), Some(id)) = (dec(&r.client_data), dec(&r.public_key), dec(&r.id)) else { return err(StatusCode::BAD_REQUEST, "Bad data.") };
    if id.is_empty() || id.len() > 512 || !check_client_data(&cd, "register", "webauthn.create", &origin) {
        return err(StatusCode::BAD_REQUEST, "That request expired or came from another address. Try again.");
    }
    if key_from_spki(&spki).is_none() {
        return err(StatusCode::BAD_REQUEST, "This passkey uses a key type that is not supported (needs ES256).");
    }
    let name = r.name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Passkey".into());
    match st.db.passkey_add(B64.encode(&id), B64.encode(&spki), name).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => {
            tracing::error!("passkey save failed: {e:#}");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Could not save the passkey.")
        }
    }
}

#[derive(Deserialize)]
pub struct Del {
    id: String,
}
pub async fn delete(State(st): State<Shared>, Form(f): Form<Del>) -> Redirect {
    if let Err(e) = st.db.passkey_delete(f.id).await {
        tracing::warn!("passkey delete failed: {e:#}");
    }
    Redirect::to("/settings#signin")
}

// ---- sign-in (public)

pub async fn login_options(headers: HeaderMap) -> Response {
    let (_, rp) = site(&headers);
    let Some(ch) = new_challenge("login") else { return err(StatusCode::TOO_MANY_REQUESTS, "Try again in a moment.") };
    Json(json!({ "challenge": ch, "rpId": rp, "userVerification": "preferred", "allowCredentials": [], "timeout": 60000 })).into_response()
}

#[derive(Deserialize)]
pub struct Assertion {
    id: String,
    #[serde(rename = "authenticatorData")]
    auth_data: String,
    #[serde(rename = "clientDataJSON")]
    client_data: String,
    signature: String,
    next: Option<String>,
}
pub async fn login_verify(State(st): State<Shared>, headers: HeaderMap, Json(a): Json<Assertion>) -> Response {
    let bad = || err(StatusCode::UNAUTHORIZED, "That passkey was not accepted.");
    let (origin, rp) = site(&headers);
    let (Some(ad), Some(cd), Some(sig), Some(id)) = (dec(&a.auth_data), dec(&a.client_data), dec(&a.signature), dec(&a.id)) else { return bad() };
    if !check_client_data(&cd, "login", "webauthn.get", &origin) || ad.len() < 37 {
        return bad();
    }
    if ad[..32] != Sha256::digest(rp.as_bytes())[..] || ad[32] & 1 == 0 {
        return bad(); // wrong site, or no user presence
    }
    // A passkey that did not check who you are (no PIN, face or fingerprint) is only one factor.
    if ad[32] & 4 == 0 && super::twofa::enabled(&st).await {
        return err(StatusCode::UNAUTHORIZED, "Two-step verification is on: use a passkey that asks for your fingerprint, face or PIN, or use your password and code.");
    }
    let Ok(Some((pk, last))) = st.db.passkey_get(B64.encode(&id)).await else { return bad() };
    let Some(key) = dec(&pk).and_then(|s| key_from_spki(&s)) else { return bad() };
    let Ok(sig) = Signature::from_der(&sig) else { return bad() };
    let mut msg = ad.clone();
    msg.extend_from_slice(&Sha256::digest(&cd));
    if key.verify(&msg, &sig).is_err() {
        return bad();
    }
    // A counter that goes backwards means a cloned authenticator (many passkeys always send 0).
    let count = i64::from(u32::from_be_bytes([ad[33], ad[34], ad[35], ad[36]]));
    if (count != 0 || last != 0) && count <= last {
        return bad();
    }
    let _ = st.db.passkey_used(B64.encode(&id), count).await;
    match login::issue(&st, &headers).await {
        Ok(c) => {
            let mut r = Json(json!({ "ok": true, "next": login::safe_next(a.next.as_deref().unwrap_or("/")) })).into_response();
            r.headers_mut().append(header::SET_COOKIE, c);
            r
        }
        Err(e) => {
            tracing::error!("could not start a session: {e:#}");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Could not sign in, see the server log.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::{signature::Signer, SigningKey};

    #[test]
    fn challenges_are_single_use() {
        let c = new_challenge("login").unwrap();
        assert!(!take_challenge(&c, "register"));
        let c = new_challenge("login").unwrap();
        assert!(take_challenge(&c, "login"));
        assert!(!take_challenge(&c, "login"));
    }
    #[test]
    fn site_from_headers() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, "coach.example.com:8443".parse().unwrap());
        h.insert("x-forwarded-proto", "https".parse().unwrap());
        assert_eq!(site(&h), ("https://coach.example.com:8443".into(), "coach.example.com".into()));
    }
    #[test]
    fn verifies_an_es256_assertion() {
        let sk = SigningKey::from_slice(&[7u8; 32]).unwrap();
        let point = sk.verifying_key().to_encoded_point(false);
        // 26-byte SPKI header for a P-256 key, then the 65-byte point.
        let mut spki = hex_header();
        spki.extend_from_slice(point.as_bytes());
        let key = key_from_spki(&spki).unwrap();
        let msg = b"authdata-and-hash";
        let sig: Signature = sk.sign(msg);
        assert!(key.verify(msg, &Signature::from_der(sig.to_der().as_bytes()).unwrap()).is_ok());
        assert!(key.verify(b"other", &sig).is_err());
        assert!(key_from_spki(&spki[..90]).is_none());
    }
    fn hex_header() -> Vec<u8> {
        vec![0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00]
    }
}
