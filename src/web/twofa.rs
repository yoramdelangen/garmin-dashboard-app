//! Two-step verification with an authenticator app (TOTP, RFC 6238) and one-time recovery codes.
//! The secret is sealed in the vault (`totp_secret`); recovery codes are stored only as hashes.
use super::{login, pages, views};
use crate::state::Shared;
use axum::{
    extract::{Form, State},
    http::{header, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use hmac::{Hmac, Mac};
use maud::{html, Markup};
use serde::Deserialize;
use sha1::Sha1;
use sha2::{Digest, Sha256};

const SECRET: &str = "totp_secret";
const PENDING: &str = "totp_pending";

// ---- the algorithm

fn code_at(secret: &[u8], step: u64) -> u32 {
    let mut m = <Hmac<Sha1> as Mac>::new_from_slice(secret).expect("any key length");
    m.update(&step.to_be_bytes());
    let h = m.finalize().into_bytes();
    let o = (h[19] & 0xf) as usize;
    (u32::from_be_bytes([h[o], h[o + 1], h[o + 2], h[o + 3]]) & 0x7fff_ffff) % 1_000_000
}
/// The time step a 6-digit `code` is valid for (this one or a neighbour), if it is newer than `last`.
fn check_code(secret: &[u8], code: &str, now_secs: u64, last: u64) -> Option<u64> {
    let code = code.trim().replace(' ', "");
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let now = now_secs / 30;
    (now.saturating_sub(1)..=now + 1).find(|&s| s > last && login::same(&format!("{:06}", code_at(secret, s)), &code))
}
fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
fn base32(data: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let (mut out, mut buf, mut bits) = (String::new(), 0u32, 0);
    for &b in data {
        buf = (buf << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(A[((buf >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(A[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn unhex(s: &str) -> Option<Vec<u8>> {
    (s.len() % 2 == 0).then(|| (0..s.len()).step_by(2).filter_map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect())
}
fn random(n: usize) -> Option<Vec<u8>> {
    let mut v = vec![0u8; n];
    getrandom::getrandom(&mut v).ok()?;
    Some(v)
}
fn norm_recovery(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase()
}
fn recovery_hash(s: &str) -> String {
    hex(&Sha256::digest(norm_recovery(s).as_bytes()))
}
/// Eight codes like `k3f9a-x2m7q`, to show once.
fn new_recovery_codes() -> Option<Vec<String>> {
    const A: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    (0..8)
        .map(|_| {
            let r = random(10)?;
            let c: String = r.iter().map(|b| A[*b as usize % A.len()] as char).collect();
            Some(format!("{}-{}", &c[..5], &c[5..]))
        })
        .collect()
}

// ---- state

pub async fn enabled(st: &Shared) -> bool {
    st.db.setting_get("totp_on").await.ok().flatten().as_deref() == Some("1")
}
async fn secret(st: &Shared, name: &str) -> Option<Vec<u8>> {
    let blob = st.db.secret_get(name).await.ok().flatten()?;
    unhex(&st.open_secret(name, &blob)?)
}
async fn last_step(st: &Shared) -> u64 {
    st.db.setting_get("totp_last").await.ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// A code from the app, or an unused recovery code. Each is good once.
pub async fn verify(st: &Shared, input: &str) -> bool {
    if let Some(sec) = secret(st, SECRET).await {
        let last = last_step(st).await;
        if let Some(step) = check_code(&sec, input, unix_now(), last) {
            let _ = st.db.setting_put("totp_last", &step.to_string()).await;
            return true;
        }
    }
    let n = norm_recovery(input);
    n.len() == 10 && st.db.recovery_use(recovery_hash(&n)).await.unwrap_or(false)
}

// ---- pages (all need a signed-in session: the login middleware guards them)

#[derive(Deserialize)]
pub struct CodeForm {
    code: String,
}

fn codes_page(codes: &[String]) -> Markup {
    views::layout("Recovery codes", "more", html! {
        (pages::header("Recovery codes", "", Some("/settings")))
        section.card {
            p { b { "Save these now." } " Each code works once if you lose your authenticator. They are not shown again." }
            ul.codes { @for c in codes { li { code { (c) } } } }
            a.btn.full href="/settings#signin" { "I saved them" }
        }
    })
}

pub async fn start(State(st): State<Shared>) -> Response {
    if enabled(&st).await {
        return Redirect::to("/settings#signin").into_response();
    }
    let Some(sec) = random(20) else { return StatusCode::INTERNAL_SERVER_ERROR.into_response() };
    if st.put_secret(PENDING, &hex(&sec)).await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    setup_page(&sec, None)
}
fn setup_page(sec: &[u8], err: Option<&str>) -> Response {
    let key = base32(sec);
    let uri = format!("otpauth://totp/Coach:coach?secret={key}&issuer=Coach&algorithm=SHA1&digits=6&period=30");
    let svg = qrcode::QrCode::new(uri.as_bytes())
        .map(|q| q.render::<qrcode::render::svg::Color>().min_dimensions(240, 240).quiet_zone(true).dark_color(qrcode::render::svg::Color("#000000")).light_color(qrcode::render::svg::Color("#ffffff")).build())
        .unwrap_or_default();
    let page = views::layout("Two-step verification", "more", html! {
        (pages::header("Two-step verification", "", Some("/settings")))
        section.card {
            p { "1. Scan this with an authenticator app (1Password, Google Authenticator, Authy, Apple Passwords)." }
            div.qr { (maud::PreEscaped(svg)) }
            p.muted { "Cannot scan? Type this key into the app:" }
            p { code.break { (key) } }
            p { "2. Enter the 6-digit code the app shows." }
            @if let Some(e) = err { div.error role="alert" { (e) } }
            form.stack method="post" action="/2fa/enable" {
                input type="text" name="code" inputmode="numeric" autocomplete="one-time-code" pattern="[0-9 ]*" maxlength="7" placeholder="123456" required autofocus;
                button.btn.full { "Turn on" }
            }
        }
    });
    ([(header::CACHE_CONTROL, "no-store")], page).into_response()
}

pub async fn enable(State(st): State<Shared>, Form(f): Form<CodeForm>) -> Response {
    let Some(sec) = secret(&st, PENDING).await else { return Redirect::to("/settings#signin").into_response() };
    if check_code(&sec, &f.code, unix_now(), 0).is_none() {
        return setup_page(&sec, Some("That code is not right. Check that the clock on your phone is correct, and try the next code."));
    }
    let Some(codes) = new_recovery_codes() else { return StatusCode::INTERNAL_SERVER_ERROR.into_response() };
    let saved = async {
        st.put_secret(SECRET, &hex(&sec)).await?;
        st.db.recovery_set(codes.iter().map(|c| recovery_hash(c)).collect()).await?;
        st.db.setting_put("totp_last", &(unix_now() / 30).to_string()).await?;
        st.db.setting_put("totp_on", "1").await?;
        st.db.secret_del(PENDING).await
    }
    .await;
    if let Err(e) = saved {
        tracing::error!("could not turn on two-step verification: {e:#}");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    ([(header::CACHE_CONTROL, "no-store")], codes_page(&codes)).into_response()
}

pub async fn disable(State(st): State<Shared>, Form(f): Form<CodeForm>) -> Response {
    if enabled(&st).await {
        if !verify(&st, &f.code).await {
            return Redirect::to("/settings?twofa=bad#signin").into_response();
        }
        let _ = st.db.setting_put("totp_on", "0").await;
        let _ = st.db.secret_del(SECRET).await;
        let _ = st.db.recovery_set(vec![]).await;
    }
    Redirect::to("/settings#signin").into_response()
}

pub async fn new_codes(State(st): State<Shared>, Form(f): Form<CodeForm>) -> Response {
    if !enabled(&st).await || !verify(&st, &f.code).await {
        return Redirect::to("/settings?twofa=bad#signin").into_response();
    }
    let Some(codes) = new_recovery_codes() else { return StatusCode::INTERNAL_SERVER_ERROR.into_response() };
    if st.db.recovery_set(codes.iter().map(|c| recovery_hash(c)).collect()).await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    ([(header::CACHE_CONTROL, "no-store")], codes_page(&codes)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_rfc_6238_vector() {
        // RFC 6238 appendix B, SHA-1, secret "12345678901234567890", T = 59 s -> 94287082 (8 digits) -> 287082.
        let s = b"12345678901234567890";
        assert_eq!(code_at(s, 59 / 30), 287082);
        assert_eq!(code_at(s, 1111111109 / 30), 81804);
    }
    #[test]
    fn accepts_neighbours_but_not_replays() {
        let s = b"12345678901234567890";
        let c = format!("{:06}", code_at(s, 100));
        assert_eq!(check_code(s, &c, 100 * 30 + 5, 0), Some(100));
        assert_eq!(check_code(s, &c, 101 * 30 + 5, 0), Some(100)); // a step late
        assert_eq!(check_code(s, &c, 103 * 30, 0), None); // too late
        assert_eq!(check_code(s, &c, 100 * 30, 100), None); // already used
        assert_eq!(check_code(s, "12345", 3000, 0), None);
        assert_eq!(check_code(s, "abcdef", 3000, 0), None);
    }
    #[test]
    fn base32_and_recovery() {
        assert_eq!(base32(b"foobar"), "MZXW6YTBOI");
        assert_eq!(norm_recovery("K3F9A-X2M7Q "), "k3f9ax2m7q");
        assert_eq!(recovery_hash("k3f9a-x2m7q"), recovery_hash("K3F9AX2M7Q"));
        let codes = new_recovery_codes().unwrap();
        assert_eq!(codes.len(), 8);
        assert!(codes.iter().all(|c| norm_recovery(c).len() == 10));
    }
}
