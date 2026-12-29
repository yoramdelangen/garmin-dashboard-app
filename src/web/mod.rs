mod changelog;
mod login;
mod passkey;
mod twofa;

pub(crate) use pages::parse_date;
pub(crate) use pages2::{clean, parse_target};
mod md;
mod organise;
mod pages;
mod pages2;
mod planpage;
mod running;
mod setup;
mod today;
mod views;

use crate::{coach, garmin::sync, predict, state::Shared};
use axum::{
    extract::{Form, Query, Request, State},
    http::{header, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use maud::{html, Markup};
use serde::Deserialize;
use serde_json::Value;
use tower_http::{compression::CompressionLayer, services::ServeDir, trace::TraceLayer};

pub struct AppError(anyhow::Error);
impl<E: Into<anyhow::Error>> From<E> for AppError {
    fn from(e: E) -> Self {
        Self(e.into())
    }
}
impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        tracing::error!("{:#}", self.0);
        (StatusCode::INTERNAL_SERVER_ERROR, html! { div.error { "⚠ " (format!("{:#}", self.0)) } }).into_response()
    }
}
type Res<T> = Result<T, AppError>;

pub fn router(st: Shared) -> Router {
    Router::new()
        .route("/", get(dashboard))
        .route("/summary", get(summary))
        .route("/sync", post(sync_now))
        .route("/running", get(running::overview))
        .route("/running/{id}", get(running::detail))
        .route("/coach", get(pages2::coach))
        .route("/coach/chat", post(coach_chat))
        .route("/activity", get(pages::activity))
        .route("/activity/{id}", get(pages::activity_detail))
        .route("/activity/{id}/score", post(pages::score_post))
        .route("/activity/{id}/pain", post(pages::pain_post))
        .route("/sleep", get(pages::sleep))
        .route("/recommendation/{id}", get(pages::recommendation))
        .route("/recommendation/{id}/approve", post(pages::rec_approve))
        .route("/recommendation/{id}/decline", post(pages::rec_decline))
        .route("/notifications", get(pages::notifications))
        .route("/memory", get(pages::memory))
        .route("/more", get(pages::more))
        .route("/changelog", get(changelog::page))
        .route("/settings", get(pages::settings).post(pages::settings_post))
        .route("/settings/mcp-token", post(pages2::mcp_token))
        .route("/training", get(planpage::page))
        .route("/schedule", get(planpage::page))
        .route("/schedule/new", post(pages2::schedule_new))
        .route("/schedule/slot", post(pages2::slot_add))
        .route("/schedule/slot/{id}/delete", post(pages2::slot_del))
        .route("/library", get(pages2::library))
        .route("/library/new", post(pages2::library_new))
        .route("/workout/{id}", get(pages2::workout))
        .route("/exercises", get(pages2::exercises))
        .route("/exercises/import", post(pages2::exercises_import))
        .route("/exercise/{id}", get(pages2::exercise))
        .route("/goals/plan", get(pages2::goal_plan))
        .route("/goals/aim", post(pages2::aim_add))
        .route("/goals/aim/{id}/done", post(pages2::aim_done))
        .route("/goals/prioritise", post(pages2::goals_prioritise))
        .route("/goals/weight", post(pages2::weight_add))
        .route("/zones", get(pages2::zones).post(pages2::zones_post))
        .route("/gear", get(pages2::gear).post(pages2::gear_add))
        .route("/gear/{id}/retire", post(pages2::gear_retire))
        .route("/events", get(pages2::events).post(pages2::event_add))
        .route("/events/new", get(pages2::event_new))
        .route("/event/{id}", get(pages2::event))
        .route("/event/{id}/pain", post(pages2::event_pain))
        .route("/event/{id}/close", post(pages2::event_close))
        .route("/checkin", post(today::checkin_post))
        .route("/ask", post(today::ask_post))
        .route("/sleep/log", post(today::sleep_log))
        .route("/sessions", get(organise::sessions))
        .route("/session/start", post(organise::session_start))
        .route("/session/{id}/rename", post(organise::session_rename))
        .route("/session/{id}/pin", post(organise::session_pin))
        .route("/session/{id}/delete", post(organise::session_delete))
        .route("/session/{id}/tag", post(organise::session_tag_add))
        .route("/session/{id}/untag", post(organise::session_tag_remove))
        .route("/tags", get(organise::tags_page).post(organise::tag_create))
        .route("/tags/{id}", post(organise::tag_update))
        .route("/tags/{id}/delete", post(organise::tag_delete))
        .route("/session/new", post(pages2::session_new))
        .route("/session/{id}", get(pages2::session))
        .route("/session/{id}/ask", post(pages2::session_ask))
        .route("/session/{id}/send", post(pages2::session_send))
        .route("/chat/image/{id}", get(pages2::chat_image))
        .route("/session/{id}/events", get(pages2::session_events))
        .route("/mcp", post(pages2::mcp))
        .route("/plans", get(planpage::page))
        .route("/training/session/{id}", get(planpage::session))
        .route("/training/session/{id}/chat", post(planpage::chat_session))
        .route("/training/session/{id}/ask", post(planpage::ask_session))
        .route("/plans/chat", post(planpage::chat_plan))
        .route("/plans/ask", post(planpage::ask_plan))
        .route("/plans/generate", post(planpage::generate))
        .route("/plans/days", post(planpage::days_save))
        .route("/plans/{id}/activate", post(planpage::activate))
        .route("/plans/{id}/discard", post(planpage::discard))
        .route("/plans/{id}/cancel", post(planpage::cancel))
        .route("/plans/nudge/{id}/accept", post(planpage::nudge_accept))
        .route("/plans/nudge/{id}/dismiss", post(planpage::nudge_dismiss))
        .route("/goals", get(pages2::goals).post(goals_add))
        .route("/setup", get(setup::page))
        .route("/setup/password", post(setup::password))
        .route("/setup/garmin", post(setup::garmin))
        .route("/setup/ai", post(setup::ai))
        .route("/setup/ai/model", post(setup::ai_model))
        .route("/setup/ai/cli", post(setup::ai_cli))
        .route("/setup/cli/login", post(setup::cli_login))
        .route("/setup/cli/code", post(setup::cli_code))
        .route("/setup/cli/cancel", post(setup::cli_cancel))
        .route("/setup/cli/status", get(setup::cli_status))
        .route("/sw.js", get(pages2::service_worker))
        .route("/push/key", get(pages2::push_key))
        .route("/push/subscribe", post(pages2::push_subscribe))
        .route("/push/unsubscribe", post(pages2::push_unsubscribe))
        .route("/push/test", post(pages2::push_test))
        .route("/setup/ai/skip", post(setup::ai_skip))
        .route("/setup/finish", post(setup::finish))
        .route("/setup/demo", post(setup::demo))
        .route("/login", get(login::page).post(login::submit))
        .route("/logout", post(login::logout))
        .route("/login/2fa", post(login::submit_code))
        .route("/2fa/start", post(twofa::start))
        .route("/2fa/enable", post(twofa::enable))
        .route("/2fa/disable", post(twofa::disable))
        .route("/2fa/codes", post(twofa::new_codes))
        .route("/login/device", post(login::device))
        .route("/login/link/{token}", get(login::link_page))
        .route("/login/link", post(login::link_use))
        .route("/passkey/register/options", post(passkey::register_options))
        .route("/passkey/register/finish", post(passkey::register_finish))
        .route("/passkey/delete", post(passkey::delete))
        .route("/passkey/login/options", post(passkey::login_options))
        .route("/passkey/login/verify", post(passkey::login_verify))
        .route("/healthz", get(|| async { "ok" }))
        .nest_service("/static", ServeDir::new("static"))
        .layer(middleware::from_fn(datastar_sse))
        .layer(middleware::from_fn_with_state(st.clone(), require_login))
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http())
        .with_state(st)
}

async fn require_login(State(st): State<Shared>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    // /mcp has its own bearer token; /static holds only the public look of the app (needed by the sign-in page).
    if path == "/healthz" || path == "/mcp" || path == "/login" || path == "/login/2fa" || path.starts_with("/login/link") || path.starts_with("/passkey/login/") || path.starts_with("/static/") {
        return next.run(req).await;
    }
    // Fail closed: stored secrets can't be decrypted, so never expose the open first-run wizard.
    if st.marker("locked") {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Locked: the vault master key does not match the stored secrets. Restore data/app/secrets/master_key, \
             or reset the stored secrets (see README: Recovery).",
        )
            .into_response();
    }
    // Until a password exists (first run) only the setup wizard is reachable, without signing in.
    if let Some((u, p)) = st.auth() {
        if !login::allowed(&st, req.headers(), &u, &p).await {
            return not_signed_in(&req);
        }
    }
    // First run: send everything to the setup wizard.
    if !st.marker("onboarded") && !path.starts_with("/setup") && !path.starts_with("/static") {
        return axum::response::Redirect::to("/setup").into_response();
    }
    // Signed in: remember the username on this device so the sign-in form can pre-fill it next time.
    let remember = st.auth().map(|(u, _)| u).filter(|u| !login::has_user_cookie(req.headers(), u)).and_then(|u| login::user_cookie(&u, login::https(req.headers())));
    let mut res = next.run(req).await;
    if let Some(c) = remember {
        res.headers_mut().append(header::SET_COOKIE, c);
    }
    res
}

/// Not signed in: a page request gets the sign-in form right there (same address, no redirect);
/// Datastar requests reload the page so it shows that form; anything else gets a plain 401.
fn not_signed_in(req: &Request) -> Response {
    let wants_page = req.method() == axum::http::Method::GET;
    if req.headers().contains_key("datastar-request") {
        return Response::builder()
            .header(header::CONTENT_TYPE, "text/event-stream")
            .header(header::CACHE_CONTROL, "no-cache")
            .body(axum::body::Body::from("event: datastar-patch-elements\ndata: mode append\ndata: selector body\ndata: elements <script>location.reload()</script>\n\n"))
            .unwrap();
    }
    if wants_page {
        let here = login::safe_next(req.uri().path_and_query().map(|x| x.as_str()).unwrap_or("/"));
        return (StatusCode::UNAUTHORIZED, [(header::CACHE_CONTROL, "no-store")], login::form_page(&here, &login::known_user(req.headers()), None, None)).into_response();
    }
    (StatusCode::UNAUTHORIZED, "sign in required").into_response()
}

async fn dashboard(State(st): State<Shared>) -> Res<Markup> {
    let daily = st.db.recent_daily(14).await?;
    let ready = crate::readiness::compute(&daily);
    if let Err(e) = crate::insights::ensure_recommendation(&st).await { tracing::warn!("recommendation failed: {e:#}"); }
    let extras = pages::home_extras(&st).await?;
    let parts = today::parts(&st, &daily, ready.as_ref().map(|r| r.score as i32)).await?;
    Ok(views::dashboard(&daily, st.garmin().configured(), ready, extras, parts))
}

#[derive(Deserialize)]
struct Days {
    days: Option<i64>,
}
async fn summary(State(st): State<Shared>, Query(q): Query<Days>) -> Res<Markup> {
    let days = q.days.unwrap_or(7).clamp(1, 180);
    let daily = st.db.recent_daily(days).await?;
    let acts = st.db.recent_activities(100).await?;
    Ok(html! { div #summary { (views::summary(days, &daily, &acts)) } })
}

async fn sync_now(State(st): State<Shared>) -> Res<Markup> {
    let n = sync::sync_days(&st.garmin(), &st.db, 7).await?;
    if let Err(e) = crate::insights::after_sync(&st).await { tracing::warn!("insights failed: {e:#}"); }
    let daily = st.db.recent_daily(14).await?;
    let ready = crate::readiness::compute(&daily).map(|r| r.score as i32);
    let parts = today::parts(&st, &daily, ready).await?;
    Ok(html! {
        div #toast.toast { "Synced " (n) " days" }
        (parts.night)
        (views::dashboard_body(&daily))
    })
}

#[derive(Deserialize)]
struct Chat {
    q: String,
}
async fn coach_chat(State(st): State<Shared>, Form(f): Form<Chat>) -> Res<Markup> {
    let answer = coach::ask(&st, &f.q).await.unwrap_or_else(|e| format!("⚠ {e:#}"));
    Ok(html! { (views::bubble("user", &f.q)) (views::bubble("assistant", &answer)) })
}

pub(crate) async fn goal_rows(st: &Shared) -> anyhow::Result<Vec<(Value, Option<predict::Projection>)>> {
    let daily = st.db.recent_daily(60).await?;
    let today = chrono::Local::now().date_naive();
    let mut out = vec![];
    for g in st.db.goals().await? {
        let proj = g["metric"].as_str().and_then(|m| {
            let dl = g["deadline"]
                .as_str()
                .and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
                .map(|d| (d - today).num_days() as f64);
            predict::project(&coach::series(&daily, m), g["target"].as_f64()?, dl)
        });
        out.push((g, proj));
    }
    Ok(out)
}

#[derive(Deserialize)]
struct NewGoal {
    name: String,
    metric: String,
    target: f64,
    deadline: String,
}
async fn goals_add(State(st): State<Shared>, Form(f): Form<NewGoal>) -> Res<Markup> {
    st.db.add_goal(&f.name, &f.metric, f.target, &f.deadline).await?;
    Ok(views::goals(&goal_rows(&st).await?))
}

/// Datastar wants server-sent events. Handlers keep returning plain HTML fragments (or redirects); when the request
/// comes from Datastar (header `Datastar-Request`), we wrap them: a fragment becomes a `datastar-patch-elements`
/// event (morphed into the page by element id), a redirect becomes a tiny navigation event.
async fn datastar_sse(req: Request, next: Next) -> Response {
    let ds = req.headers().contains_key("datastar-request");
    let res = next.run(req).await;
    if !ds {
        return res;
    }
    let sse = |data: String| {
        Response::builder()
            .header(header::CONTENT_TYPE, "text/event-stream")
            .header(header::CACHE_CONTROL, "no-cache")
            .body(axum::body::Body::from(data))
            .unwrap()
    };
    let cookies: Vec<_> = res.headers().get_all(header::SET_COOKIE).iter().cloned().collect();
    if res.status().is_redirection() {
        if let Some(loc) = res.headers().get(header::LOCATION).and_then(|v| v.to_str().ok()) {
            let loc = serde_json::to_string(loc).unwrap_or_default();
            let mut out = sse(format!("event: datastar-patch-elements\ndata: mode append\ndata: selector body\ndata: elements <script>location.assign({loc})</script>\n\n"));
            for c in cookies {
                out.headers_mut().append(header::SET_COOKIE, c); // keep a sign-in cookie set by the redirecting handler
            }
            return out;
        }
    }
    let is_html = res.status().is_success() && res.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|t| t.starts_with("text/html"));
    if !is_html {
        return res;
    }
    let (parts, body) = res.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, 2 << 20).await else { return Response::from_parts(parts, axum::body::Body::empty()) };
    let text = String::from_utf8_lossy(&bytes);
    if text.trim_start().to_ascii_lowercase().starts_with("<!doctype") {
        // A full page (e.g. after a redirect target): navigate instead of morphing.
        return Response::from_parts(parts, axum::body::Body::from(bytes));
    }
    let mut out = String::from("event: datastar-patch-elements\n");
    for line in text.lines() {
        out.push_str("data: elements ");
        out.push_str(line);
        out.push('\n');
    }
    out.push('\n');
    sse(out)
}
