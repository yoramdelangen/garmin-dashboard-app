//! Sign-in: a login page, a random session cookie (only its SHA-256 is stored) and a logout.
//! HTTP Basic is still accepted when a script sends it, but the browser is never prompted for it.
use super::views;
use crate::state::Shared;
use axum::{
    extract::{Form, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use base64::Engine;
use maud::{html, Markup};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

pub const COOKIE: &str = "coach_session";
const USER_COOKIE: &str = "coach_user";

fn sha(s: &str) -> [u8; 32] {
    Sha256::digest(s.as_bytes()).into()
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
/// Compares two secrets without stopping at the first difference.
pub fn same(a: &str, b: &str) -> bool {
    let (x, y) = (sha(a), sha(b));
    x.iter().zip(y.iter()).fold(0u8, |acc, (p, q)| acc | (p ^ q)) == 0
}

fn cookie_value(h: &HeaderMap, name: &str) -> Option<String> {
    let all = h.get(header::COOKIE)?.to_str().ok()?;
    all.split(';').filter_map(|kv| kv.trim().split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
}
fn is_https(h: &HeaderMap) -> bool {
    h.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).is_some_and(|v| v.eq_ignore_ascii_case("https"))
}
fn set_cookie(value: &str, max_age: i64, secure: bool) -> HeaderValue {
    let s = format!("{COOKIE}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{}", if secure { "; Secure" } else { "" });
    HeaderValue::from_str(&s).unwrap_or_else(|_| HeaderValue::from_static(""))
}

/// The username this browser signed in with before (to pre-fill the form). Not a secret.
pub fn known_user(h: &HeaderMap) -> String {
    cookie_value(h, USER_COOKIE).filter(|v| v.len() <= 40 && v.chars().all(|c| c.is_ascii_alphanumeric() || "._@-".contains(c))).unwrap_or_default()
}
pub fn has_user_cookie(h: &HeaderMap, user: &str) -> bool {
    known_user(h) == user
}
pub fn user_cookie(user: &str, secure: bool) -> Option<HeaderValue> {
    let ok = !user.is_empty() && user.len() <= 40 && user.chars().all(|c| c.is_ascii_alphanumeric() || "._@-".contains(c));
    ok.then(|| HeaderValue::from_str(&format!("{USER_COOKIE}={user}; Path=/; SameSite=Lax; Max-Age=31536000{}", if secure { "; Secure" } else { "" })).ok()).flatten()
}
pub fn https(h: &HeaderMap) -> bool {
    is_https(h)
}

/// Starts a session for this browser and returns the Set-Cookie header value.
pub async fn issue(st: &Shared, headers: &HeaderMap) -> anyhow::Result<HeaderValue> {
    let mut raw = [0u8; 32];
    getrandom::getrandom(&mut raw).map_err(|e| anyhow::anyhow!("no randomness: {e}"))?;
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw);
    let agent = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    st.db.login_create(hex(&sha(&token)), agent).await?;
    Ok(set_cookie(&token, crate::db::LOGIN_DAYS * 86400, is_https(headers)))
}

/// Does this request carry a valid session cookie, or (for scripts) correct Basic credentials?
pub async fn allowed(st: &Shared, headers: &HeaderMap, user: &str, pass: &str) -> bool {
    if let Some(tok) = cookie_value(headers, COOKIE) {
        if tok.len() <= 64 && st.db.login_valid(hex(&sha(&tok))).await.unwrap_or(false) {
            return true;
        }
    }
    // With two-step verification on, a bare password must not be enough.
    if super::twofa::enabled(st).await {
        return false;
    }
    if let Some(b) = headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()).and_then(|h| h.strip_prefix("Basic ")) {
        if let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(b.trim()) {
            if let Ok(s) = String::from_utf8(raw) {
                if let Some((u, p)) = s.split_once(':') {
                    // Evaluate both so the time does not tell which one was wrong.
                    let (a, b) = (same(u, user), same(p, pass));
                    return a & b;
                }
            }
        }
    }
    false
}

/// Only local paths: starts with one slash, never `//host` or `/\host`.
pub fn safe_next(n: &str) -> String {
    let ok = n.starts_with('/') && !n.starts_with("//") && !n.starts_with("/\\") && !n.contains('\n') && !n.contains('\r') && n.len() < 500;
    if ok && !n.starts_with("/login") && !n.starts_with("/logout") { n.to_string() } else { "/".into() }
}

// ---- brute-force throttle (per client address; in memory, resets on restart)

const MAX_FAILS: u32 = 6;
const WINDOW: Duration = Duration::from_secs(15 * 60);

fn throttle() -> &'static Mutex<HashMap<String, (u32, Instant)>> {
    static T: OnceLock<Mutex<HashMap<String, (u32, Instant)>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(HashMap::new()))
}
fn client(h: &HeaderMap) -> String {
    h.get("x-forwarded-for").and_then(|v| v.to_str().ok()).and_then(|v| v.split(',').next()).map(|s| s.trim().chars().take(60).collect()).unwrap_or_else(|| "local".into())
}
fn locked_out(who: &str) -> Option<u64> {
    let mut t = throttle().lock().ok()?;
    t.retain(|_, (_, at)| at.elapsed() < WINDOW);
    let (n, at) = *t.get(who)?;
    (n >= MAX_FAILS).then(|| (WINDOW.saturating_sub(at.elapsed())).as_secs() / 60 + 1)
}
fn note_fail(who: &str) {
    if let Ok(mut t) = throttle().lock() {
        let e = t.entry(who.to_string()).or_insert((0, Instant::now()));
        e.0 += 1;
        e.1 = Instant::now();
    }
}
fn clear_fails(who: &str) {
    if let Ok(mut t) = throttle().lock() {
        t.remove(who);
    }
}

// ---- pages

#[derive(Deserialize)]
pub struct NextQ {
    next: Option<String>,
    out: Option<String>,
}

pub(super) fn form_page(next: &str, user: &str, err: Option<&str>, notice: Option<&str>) -> Markup {
    views::bare("Sign in", html! {
        div.login {
            span.logo.big { svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" { path d="M3 12h4l3-8 4 16 3-8h4" {} } }
            h1 { "Coach" }
            p.muted { "Sign in to your dashboard." }
            @if let Some(e) = err { div.error role="alert" { (e) } }
            @if let Some(n) = notice { p.okmsg { (n) } }
            form.stack method="post" action="/login" {
                input type="hidden" name="next" value=(next);
                label.f { "Username"
                    input type="text" name="username" value=(user) autocomplete="username" autocapitalize="off" autocorrect="off" spellcheck="false" required autofocus[user.is_empty()] enterkeyhint="next"; }
                label.f { "Password"
                    input type="password" name="password" autocomplete="current-password" required autofocus[!user.is_empty()] enterkeyhint="go"; }
                button.btn.full { "Sign in" }
            }
            div #pkwrap hidden {
                p.muted { "or" }
                button.btn.ghost.full #pklogin type="button" data-next=(next) { "Sign in with a passkey" }
            }
            p.muted #pkmsg role="status" {}
            script src="/static/passkey.js" defer {}
        }
    })
}

fn code_page(pending: &str, next: &str, err: Option<&str>) -> Markup {
    views::bare("Verification code", html! {
        div.login {
            h1 { "Two-step verification" }
            p.muted { "Enter the 6-digit code from your authenticator app, or one of your recovery codes." }
            @if let Some(e) = err { div.error role="alert" { (e) } }
            form.stack method="post" action="/login/2fa" {
                input type="hidden" name="pending" value=(pending);
                input type="hidden" name="next" value=(next);
                input type="text" name="code" inputmode="text" autocomplete="one-time-code" autocapitalize="off" autocorrect="off" spellcheck="false" maxlength="14" required autofocus enterkeyhint="go";
                button.btn.full { "Verify" }
            }
            a.muted href="/login" { "Start over" }
        }
    })
}

/// Passed the password, waiting for the code: token hash -> (when, wrong tries). 5 minutes, 5 tries.
fn pending() -> &'static Mutex<HashMap<String, (Instant, u32)>> {
    static P: OnceLock<Mutex<HashMap<String, (Instant, u32)>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(HashMap::new()))
}
fn new_pending() -> Option<String> {
    let mut raw = [0u8; 24];
    getrandom::getrandom(&mut raw).ok()?;
    let t = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw);
    let mut m = pending().lock().ok()?;
    m.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(300));
    if m.len() > 50 {
        return None;
    }
    m.insert(hex(&sha(&t)), (Instant::now(), 0));
    Some(t)
}

#[derive(Deserialize)]
pub struct CodeLogin {
    pending: String,
    code: String,
    next: Option<String>,
}
pub async fn submit_code(State(st): State<Shared>, headers: HeaderMap, Form(f): Form<CodeLogin>) -> Response {
    let next = safe_next(f.next.as_deref().unwrap_or("/"));
    let who = client(&headers);
    let key = hex(&sha(&f.pending));
    let live = pending().lock().ok().is_some_and(|m| m.get(&key).is_some_and(|(at, n)| at.elapsed() < Duration::from_secs(300) && *n < 5));
    if !live || locked_out(&who).is_some() {
        return (StatusCode::UNAUTHORIZED, form_page(&next, &known_user(&headers), Some("That sign-in expired. Enter your password again."), None)).into_response();
    }
    if !super::twofa::verify(&st, &f.code).await {
        note_fail(&who);
        if let Ok(mut m) = pending().lock() {
            if let Some(e) = m.get_mut(&key) {
                e.1 += 1;
            }
        }
        tokio::time::sleep(Duration::from_millis(800)).await;
        return (StatusCode::UNAUTHORIZED, code_page(&f.pending, &next, Some("That code is not right."))).into_response();
    }
    if let Ok(mut m) = pending().lock() {
        m.remove(&key);
    }
    clear_fails(&who);
    match issue(&st, &headers).await {
        Ok(c) => {
            let mut r = Redirect::to(&next).into_response();
            r.headers_mut().append(header::SET_COOKIE, c);
            r
        }
        Err(e) => {
            tracing::error!("could not start a session: {e:#}");
            (StatusCode::INTERNAL_SERVER_ERROR, form_page(&next, &known_user(&headers), Some("Could not sign in, see the server log."), None)).into_response()
        }
    }
}

pub async fn page(State(st): State<Shared>, headers: HeaderMap, Query(q): Query<NextQ>) -> Response {
    if st.auth().is_none() {
        return Redirect::to("/setup").into_response();
    }
    let notice = q.out.as_deref().map(|_| "You are signed out.");
    ([(header::CACHE_CONTROL, "no-store")], form_page(&safe_next(q.next.as_deref().unwrap_or("/")), &known_user(&headers), None, notice)).into_response()
}

#[derive(Deserialize)]
pub struct LoginForm {
    #[serde(default)]
    username: String,
    password: String,
    next: Option<String>,
}

pub async fn submit(State(st): State<Shared>, headers: HeaderMap, Form(f): Form<LoginForm>) -> Response {
    let next = safe_next(f.next.as_deref().unwrap_or("/"));
    let Some((user, pass)) = st.auth() else { return Redirect::to("/setup").into_response() };
    let who = client(&headers);
    if let Some(min) = locked_out(&who) {
        let msg = format!("Too many wrong passwords. Try again in about {min} min.");
        return (StatusCode::TOO_MANY_REQUESTS, form_page(&next, &f.username, Some(&msg), None)).into_response();
    }
    let (u_ok, p_ok) = (same(&f.username.trim().to_lowercase(), &user.to_lowercase()), same(&f.password, &pass));
    if !(u_ok & p_ok) {
        note_fail(&who);
        tokio::time::sleep(Duration::from_millis(800)).await; // slows guessing down
        return (StatusCode::UNAUTHORIZED, [(header::CACHE_CONTROL, "no-store")], form_page(&next, &f.username, Some("That username or password is not right."), None)).into_response();
    }
    if super::twofa::enabled(&st).await {
        // Password is right; the code is the second step. Failures so far are not forgiven until it passes.
        return match new_pending() {
            Some(p) => ([(header::CACHE_CONTROL, "no-store")], code_page(&p, &next, None)).into_response(),
            None => (StatusCode::TOO_MANY_REQUESTS, form_page(&next, &f.username, Some("Try again in a moment."), None)).into_response(),
        };
    }
    clear_fails(&who);
    match issue(&st, &headers).await {
        Ok(c) => {
            let mut r = Redirect::to(&next).into_response();
            r.headers_mut().append(header::SET_COOKIE, c);
            r
        }
        Err(e) => {
            tracing::error!("could not start a session: {e:#}");
            (StatusCode::INTERNAL_SERVER_ERROR, form_page(&next, &known_user(&headers), Some("Could not sign in, see the server log."), None)).into_response()
        }
    }
}

#[derive(Deserialize, Default)]
pub struct LogoutForm {
    all: Option<String>,
}

/// POST /logout: this device, or every device with `all=1`.
pub async fn logout(State(st): State<Shared>, headers: HeaderMap, Form(f): Form<LogoutForm>) -> Response {
    let res = if f.all.is_some() {
        st.db.login_delete_all().await
    } else if let Some(tok) = cookie_value(&headers, COOKIE) {
        st.db.login_delete(hex(&sha(&tok))).await
    } else {
        Ok(())
    };
    if let Err(e) = res {
        tracing::warn!("sign-out failed: {e:#}");
    }
    let mut r = Redirect::to("/login?out=1").into_response();
    r.headers_mut().append(header::SET_COOKIE, set_cookie("", 0, is_https(&headers)));
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn next_only_allows_local_paths() {
        assert_eq!(safe_next("/activity/3?tab=laps"), "/activity/3?tab=laps");
        for bad in ["//evil.com", "/\\evil.com", "https://evil.com", "evil", "/login", "/logout", "/a\nb", ""] {
            assert_eq!(safe_next(bad), "/", "{bad}");
        }
    }
    #[test]
    fn compares_secrets() {
        assert!(same("abc", "abc"));
        assert!(!same("abc", "abd"));
        assert!(!same("abc", "abcd"));
    }
    #[test]
    fn reads_the_cookie() {
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, HeaderValue::from_static("theme=orbit; coach_session=tok123; x=1"));
        assert_eq!(cookie_value(&h, COOKIE).as_deref(), Some("tok123"));
        assert!(cookie_value(&h, "nope").is_none());
    }
}

// ---- sign in another device with a QR code

fn links() -> &'static Mutex<HashMap<String, Instant>> {
    static L: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(HashMap::new()))
}
const LINK_TTL: Duration = Duration::from_secs(120);

/// POST /login/device (signed in): a one-time link for 2 minutes, shown as a QR code.
pub async fn device(headers: HeaderMap) -> Response {
    let mut raw = [0u8; 24];
    if getrandom::getrandom(&mut raw).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw);
    if let Ok(mut m) = links().lock() {
        m.retain(|_, at| at.elapsed() < LINK_TTL);
        if m.len() > 20 {
            return StatusCode::TOO_MANY_REQUESTS.into_response();
        }
        m.insert(hex(&sha(&token)), Instant::now());
    }
    let (origin, _) = super::passkey::site(&headers);
    let url = format!("{origin}/login/link/{token}");
    let svg = qrcode::QrCode::new(url.as_bytes())
        .map(|q| q.render::<qrcode::render::svg::Color>().min_dimensions(260, 260).quiet_zone(true).dark_color(qrcode::render::svg::Color("#000000")).light_color(qrcode::render::svg::Color("#ffffff")).build())
        .unwrap_or_default();
    let page = views::layout("Sign in another device", "more", html! {
        (super::pages::header("Sign in another device", "", Some("/settings")))
        section.card {
            p { "Scan this with the camera of the other device. It works once and only for 2 minutes." }
            div.qr { (maud::PreEscaped(svg)) }
            p.muted { "Or open this address on the other device:" }
            p { code.break { (url) } }
            p.muted { "If the address starts with localhost, open the app on this device by its network address first, otherwise the other device cannot reach it." }
        }
    });
    ([(header::CACHE_CONTROL, "no-store")], page).into_response()
}

/// GET shows a button instead of signing in at once, so link previews can't use the link up.
pub async fn link_page(axum::extract::Path(token): axum::extract::Path<String>) -> Response {
    let page = views::bare("Sign in this device", html! {
        div.login {
            h1 { "Sign in this device?" }
            p.muted { "Another device of yours asked for this." }
            form.stack method="post" action="/login/link" {
                input type="hidden" name="token" value=(token);
                button.btn.full { "Sign in" }
            }
        }
    });
    ([(header::CACHE_CONTROL, "no-store"), (header::REFERRER_POLICY, "no-referrer")], page).into_response()
}

#[derive(Deserialize)]
pub struct LinkForm {
    token: String,
}
pub async fn link_use(State(st): State<Shared>, headers: HeaderMap, Form(f): Form<LinkForm>) -> Response {
    let who = client(&headers);
    if locked_out(&who).is_some() {
        return (StatusCode::TOO_MANY_REQUESTS, "Too many tries.").into_response();
    }
    let ok = links().lock().ok().and_then(|mut m| m.remove(&hex(&sha(&f.token)))).is_some_and(|at| at.elapsed() < LINK_TTL);
    if !ok {
        note_fail(&who);
        return (StatusCode::UNAUTHORIZED, form_page("/", &known_user(&headers), Some("That link has expired or was already used. Make a new one on the signed-in device."), None)).into_response();
    }
    match issue(&st, &headers).await {
        Ok(c) => {
            let mut r = Redirect::to("/").into_response();
            r.headers_mut().append(header::SET_COOKIE, c);
            r
        }
        Err(e) => {
            tracing::error!("could not start a session: {e:#}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}
