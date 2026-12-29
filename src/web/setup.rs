//! First-run onboarding wizard (also serves as the Settings page afterwards).
//! Rules: nothing is written until a dashboard password exists; secrets go to the owner-only secrets dir;
//! keys are validated live and discarded if they fail; secrets are never rendered back.
use super::{views::layout, Res};
use crate::{ai::{self, cli_login::{self, Kind, Phase}, Msg}, garmin::sync, state::Shared};
use axum::{extract::{Form, Query, State}, response::{IntoResponse, Response}};
use maud::{html, Markup};
use serde::Deserialize;

type Flash = Option<(bool, String)>; // (ok?, message)

fn card(n: u8, title: &str, done: bool, optional: bool, body: Markup) -> Markup {
    html! {
        div.card {
            div.stephead {
                span class=(if done { "badge done" } else { "badge" }) { @if done { "✓" } @else { (n) } }
                b { (title) } @if optional { span.muted { " · optional" } }
            }
            (body)
        }
    }
}

async fn wizard(st: &Shared, flash: Flash) -> Markup {
    let cfg = st.cfg();
    let has_pw = cfg.app_pass.is_some();
    let garmin_ok = cfg.garmin_key.is_some();
    let ai_ok = st.llm().is_some();
    let ai_skipped = st.marker("ai_skipped");
    let onboarded = st.marker("onboarded");
    let ai_done = ai_ok || ai_skipped;
    let provider = cfg.ai_provider.clone().unwrap_or_else(|| "anthropic".to_string());
    let models: Vec<String> = st
        .db
        .setting_get(&format!("models_{provider}"))
        .await
        .ok()
        .flatten()
        .map(|s| s.lines().filter(|l| !l.is_empty()).map(String::from).collect())
        .unwrap_or_default();
    let using_cli = provider.ends_with("_cli");
    let current_model = match provider.as_str() {
        "openai" => cfg.openai_model.clone(),
        "claude_cli" => cfg.claude_cli_model.clone(),
        "codex_cli" => cfg.codex_cli_model.clone(),
        _ => cfg.anthropic_model.clone(),
    };
    let connected_label = match provider.as_str() { "claude_cli" => "Claude Code on this computer", "codex_cli" => "Codex on this computer", "openai" => "ChatGPT API", _ => "Claude API" };
    let panel_claude = cli_panel(st, Kind::Claude, None).await;
    let panel_codex = cli_panel(st, Kind::Codex, None).await;

    html! {
        div #setup {
            @if let Some((ok, msg)) = &flash {
                div class=(if *ok { "toast" } else { "error" }) { (msg) }
            }
            @if !onboarded {
                div.hero { h1 { "Your Garmin coach" } p.muted { "Two quick steps, about a minute. Your keys are encrypted and stay on this device." } }
            }

            (card(1, "Protect your dashboard", has_pw, false, html! {
                @if has_pw {
                    p.muted { "Login is active (user " b { "coach" } ")." }
                } @else {
                    form.stack data-on:submit="@post('/setup/password', {contentType: 'form'})" {
                        p.muted { "Choose a password (min 8 characters). Your username is " b { "coach" } "; you will use both to sign in on every device." }
                        input type="password" name="password" placeholder="Password" minlength="8" autocomplete="new-password" required;
                        input type="password" name="confirm" placeholder="Repeat password" minlength="8" autocomplete="new-password" required;
                        button.btn.full { "Continue" }
                    }
                }
            }))

            (card(2, "Connect Garmin", garmin_ok, false, html! {
                @if !has_pw {
                    p.muted { "Finish step 1 first." }
                } @else {
                    @if garmin_ok { p.ok { "Connected. Key stored." } }
                    form.stack data-on:submit="@post('/setup/garmin', {contentType: 'form'})" data-indicator:gbusy {
                        p.muted {
                            "Paste your Garmin Personal API key. It imports your last 30 days automatically. "
                            a href="https://developer.garmin.com/gc-developer-program/personal/personal-api/" target="_blank" rel="noopener" { "How to create one" }
                        }
                        input type="text" .secret data-1p-ignore data-lpignore="true" data-form-type="other" name="key" placeholder=(if garmin_ok { "Paste a new key to replace" } else { "Garmin Personal API key" })
                            autocomplete="off" inputmode="text" autocapitalize="off" spellcheck="false" required;
                        button.btn.full { (if onboarded { "Save & test" } else { "Connect and start" }) }
                        span.muted style="display:none" data-show="$gbusy" { "Connecting to Garmin…" }
                    }
                }
            }))

            (card(3, "AI coach (optional)", ai_done, true, html! {
                @if !has_pw {
                    p.muted { "Finish step 1 first." }
                } @else {
                    @if ai_ok {
                        p.ok { "Connected: " (connected_label) "." }
                        @if using_cli && models.is_empty() { p.muted { "Using the model the tool picks by default." } }
                        p.muted { "Pick an AI below. You can choose its model once it is connected." }
                    } @else if ai_skipped {
                        p.muted { "Skipped. The dashboard works without AI; add one any time." }
                    } @else {
                        p.muted { "Powers the Coach chat, training plans and insights. Pick how it connects:" }
                    }
                    div data-signals__ifmissing=(format!("{{prov: '{provider}'}}")) {
                        div.provpick {
                            @for (key, name, sub) in [("anthropic", "Claude", "API key"), ("openai", "ChatGPT", "API key"), ("claude_cli", "Claude Code", "command line"), ("codex_cli", "Codex", "command line")] {
                                label.prov {
                                    input type="radio" name="prov" value=(key) data-bind:prov;
                                    span { b { (name) } br; span.muted { (sub) } }
                                }
                            }
                        }
                        @if ai_ok && !models.is_empty() {
                            div data-show=(format!("$prov == '{provider}'")) {
                                form.stack data-on:submit="@post('/setup/ai/model', {contentType: 'form'})" {
                                    label.muted { "Model for " (connected_label) }
                                    select name="model" {
                                        @for m in &models { option value=(m) selected[Some(m) == current_model.as_ref()] { (m) } }
                                    }
                                    button.btn { "Use this model" }
                                }
                            }
                        }
                        @for (key, ph, url) in [("anthropic", "Claude API key", "https://console.anthropic.com/settings/keys"), ("openai", "OpenAI API key", "https://platform.openai.com/api-keys")] {
                            div data-show=(format!("$prov == '{key}'")) {
                                form.stack data-on:submit="@post('/setup/ai', {contentType: 'form'})" data-indicator:abusy {
                                    p.muted { "Paste an API key (billed per use by the provider). " a href=(url) target="_blank" rel="noopener" { "Create one" } }
                                    input type="hidden" name="provider" value=(key);
                                    input type="text" .secret data-1p-ignore data-lpignore="true" data-form-type="other" name="key" placeholder=(ph) autocomplete="off" inputmode="text" autocapitalize="off" spellcheck="false" required;
                                    button.btn.full { "Save & test" }
                                    span.muted style="display:none" data-show="$abusy" { "Testing the key…" }
                                }
                            }
                        }
                        div data-show="$prov == 'claude_cli'" { (panel_claude) }
                        div data-show="$prov == 'codex_cli'" { (panel_codex) }
                    }
                    @if !ai_ok && !ai_skipped {
                        button.chip type="button" data-on:click="@post('/setup/ai/skip')" { "Skip for now" }
                    }
                }
            }))

            @if !onboarded && has_pw {
                div.card {
                    b { "No Garmin key yet?" }
                    p.muted { "Look around with sample data first. You can connect Garmin later in Settings." }
                    button.btn.ghost.full data-on:click="@post('/setup/demo')" data-indicator:dbusy data-attr:disabled="$dbusy" { "Try with sample data" }
                }
            }
        }
    }
}

pub async fn page(State(st): State<Shared>) -> Res<Markup> {
    Ok(layout("Setup", "setup", html! {
        @if st.marker("onboarded") { header.top { h1 { "AI and Garmin" } } }
        (wizard(&st, None).await)
    }))
}

async fn fail(st: &Shared, msg: impl Into<String>) -> Res<Markup> {
    Ok(wizard(st, Some((false, msg.into()))).await)
}

#[derive(Deserialize)]
pub struct PwForm {
    password: String,
    confirm: String,
}
pub async fn password(State(st): State<Shared>, headers: axum::http::HeaderMap, Form(f): Form<PwForm>) -> Res<Response> {
    if st.auth().is_some() {
        return Ok(fail(&st, "A password is already set.").await?.into_response());
    }
    if f.password.len() < 8 || f.password != f.confirm {
        return Ok(fail(&st, "Passwords must match and be at least 8 characters.").await?.into_response());
    }
    st.put_secret("app_pass", &f.password).await?;
    st.reload().await?;
    // Sign this browser in straight away.
    let mut r = axum::response::Redirect::to("/setup").into_response();
    r.headers_mut().append(axum::http::header::SET_COOKIE, super::login::issue(&st, &headers).await?);
    Ok(r)
}

#[derive(Deserialize)]
pub struct KeyForm {
    key: String,
    provider: Option<String>,
}

const GARMIN_KEY: &str = "garmin_personal_api_key";

pub async fn garmin(State(st): State<Shared>, Form(f): Form<KeyForm>) -> Res<Response> {
    if st.auth().is_none() {
        return Ok(fail(&st, "Create the dashboard password first.").await?.into_response());
    }
    let previous = st.db.secret_get(GARMIN_KEY).await?;
    if st.put_secret(GARMIN_KEY, &f.key).await.is_err() {
        return Ok(fail(&st, "That doesn't look like a valid key.").await?.into_response());
    }
    st.reload().await?;
    match st.garmin().test().await {
        Ok(()) => {
            // First run: nothing more to ask. Import and open the dashboard.
            if !st.marker("onboarded") {
                return finish(State(st)).await;
            }
            Ok(wizard(&st, Some((true, "Garmin connected.".into()))).await.into_response())
        }
        Err(e) => {
            // Roll back so a bad key never lingers.
            st.db.secret_restore(GARMIN_KEY, previous).await?;
            st.reload().await?;
            Ok(fail(&st, format!("Garmin rejected that key ({e}). Check it and try again.")).await?.into_response())
        }
    }
}

async fn test_llm(st: &Shared) -> anyhow::Result<()> {
    match st.llm() {
        Some(llm) => llm.complete("You are a connectivity test.", &[Msg::User("Reply with: ok".into())], &[]).await.map(|_| ()),
        None => Err(anyhow::anyhow!("provider not available")),
    }
}

pub async fn ai(State(st): State<Shared>, Form(f): Form<KeyForm>) -> Res<Markup> {
    if st.auth().is_none() {
        return fail(&st, "Create the dashboard password first.").await;
    }
    let provider = f.provider.unwrap_or_default();
    if provider != "anthropic" && provider != "openai" {
        return fail(&st, "Unknown provider.").await;
    }
    let (kname, mname) = (format!("{provider}_api_key"), format!("{provider}_model"));
    let prev_key = st.db.secret_get(&kname).await?;
    let prev_provider = st.db.setting_get("ai_provider").await?;
    let prev_model = st.db.setting_get(&mname).await?;
    if st.put_secret(&kname, &f.key).await.is_err() {
        return fail(&st, "That doesn't look like a valid key.").await;
    }
    st.db.setting_put("ai_provider", &provider).await?;
    st.reload().await?;

    // 1) list the models this key can use (validates the key for free), 2) preselect one, 3) prove it works.
    let result: anyhow::Result<()> = async {
        let list = st.llm().ok_or_else(|| anyhow::anyhow!("provider not available"))?.list_models().await?;
        if list.is_empty() {
            anyhow::bail!("this key has no chat models available");
        }
        st.db.setting_put(&format!("models_{provider}"), &list.join("\n")).await?;
        let chosen = prev_model.clone().filter(|m| list.contains(m)).or_else(|| ai::pick_default(&provider, &list));
        st.db.setting_put(&mname, &chosen.unwrap_or_default()).await?;
        st.reload().await?;
        test_llm(&st).await
    }
    .await;

    match result {
        Ok(()) => {
            st.set_flag("ai_skipped", false).await?;
            st.reload().await?;
            Ok(wizard(&st, Some((true, "AI coach connected. Pick a different model below if you like.".into()))).await)
        }
        Err(e) => {
            st.db.secret_restore(&kname, prev_key).await?;
            st.db.setting_put("ai_provider", prev_provider.as_deref().unwrap_or("")).await?;
            st.db.setting_put(&mname, prev_model.as_deref().unwrap_or("")).await?;
            st.reload().await?;
            fail(&st, format!("That key didn't work: {e:#}")).await
        }
    }
}

#[derive(Deserialize)]
pub struct ModelForm {
    model: String,
}

pub async fn ai_model(State(st): State<Shared>, Form(f): Form<ModelForm>) -> Res<Markup> {
    if st.auth().is_none() {
        return fail(&st, "Create the dashboard password first.").await;
    }
    let provider = st.cfg().ai_provider.unwrap_or_else(|| "anthropic".to_string());
    let list = st.db.setting_get(&format!("models_{provider}")).await?.unwrap_or_default();
    if !list.lines().any(|m| m == f.model) {
        return fail(&st, "Unknown model.").await;
    }
    let mname = format!("{provider}_model");
    let prev = st.db.setting_get(&mname).await?;
    st.db.setting_put(&mname, &f.model).await?;
    st.reload().await?;
    match test_llm(&st).await {
        Ok(()) => Ok(wizard(&st, Some((true, format!("Model set to {}.", f.model)))).await),
        Err(e) => {
            st.db.setting_put(&mname, prev.as_deref().unwrap_or("")).await?;
            st.reload().await?;
            fail(&st, format!("That model didn't work: {e:#}")).await
        }
    }
}

pub async fn ai_skip(State(st): State<Shared>) -> Res<Markup> {
    if st.auth().is_none() {
        return fail(&st, "Create the dashboard password first.").await;
    }
    st.set_flag("ai_skipped", true).await?;
    st.reload().await?;
    Ok(wizard(&st, Some((true, "Skipped. You can add an AI key later on this page.".into()))).await)
}

pub async fn finish(State(st): State<Shared>) -> Res<Response> {
    if st.auth().is_none() || !st.garmin().configured() {
        return Ok(fail(&st, "Complete the earlier steps first.").await?.into_response());
    }
    st.set_flag("onboarded", true).await?;
    st.reload().await?;
    let bg = st.clone();
    tokio::spawn(async move {
        match sync::sync_days(&bg.garmin(), &bg.db, 30).await {
            Ok(n) => {
                tracing::info!("initial import: {n} days");
                if let Err(e) = crate::insights::after_sync(&bg).await { tracing::warn!("insights failed: {e:#}"); }
            }
            Err(e) => tracing::warn!("initial import failed: {e:#}"),
        }
    });
    Ok(([("HX-Redirect", "/")], "").into_response())
}

/// Look around with sample data (no Garmin key needed).
pub async fn demo(State(st): State<Shared>) -> Res<Response> {
    if st.auth().is_none() {
        return Ok(fail(&st, "Create the dashboard password first.").await?.into_response());
    }
    crate::seed::run(&st.db, 60).await?;
    st.set_flag("onboarded", true).await?;
    st.reload().await?;
    crate::insights::seed_exercises(&st).await?;
    crate::insights::after_sync(&st).await.ok();
    Ok(([("HX-Redirect", "/")], "").into_response())
}

#[derive(Deserialize)]
pub struct CliForm {
    kind: Option<String>,
    path: Option<String>,
}

fn kind_of(k: &Option<String>) -> Kind {
    k.as_deref().and_then(Kind::parse).unwrap_or(Kind::Claude)
}

fn saved_path(st: &Shared, kind: Kind) -> Option<String> {
    let cfg = st.cfg();
    match kind {
        Kind::Claude => cfg.claude_cli_path.or_else(ai::find_claude),
        Kind::Codex => cfg.codex_cli_path.or_else(ai::find_codex),
    }
}

fn path_ok(p: &str) -> bool {
    !p.is_empty() && p.len() <= 200 && !p.chars().any(|c| c.is_control())
}

/// One command-line tool as the AI: no key, just the tool and its own sign-in. Tested live, rolled back on failure.
async fn activate(st: &Shared, kind: Kind, path: &str) -> std::result::Result<(), String> {
    let key = kind.key();
    let (kp, km, kl) = (format!("{key}_path"), format!("{key}_model"), format!("models_{key}"));
    let prev_path = st.db.setting_get(&kp).await.ok().flatten();
    let prev_provider = st.db.setting_get("ai_provider").await.ok().flatten();
    let prev_model = st.db.setting_get(&km).await.ok().flatten();
    let _ = st.db.setting_put(&kp, path).await;
    let _ = st.db.setting_put("ai_provider", key).await;
    let _ = st.reload().await;
    let result: anyhow::Result<()> = async {
        let list = st.llm().ok_or_else(|| anyhow::anyhow!("provider not available"))?.list_models().await?;
        st.db.setting_put(&kl, &list.join("\n")).await?;
        let chosen = prev_model.clone().filter(|m| list.contains(m)).or_else(|| if kind == Kind::Codex { list.first().cloned() } else { ai::pick_default(key, &list) });
        st.db.setting_put(&km, &chosen.unwrap_or_default()).await?;
        st.reload().await?;
        test_llm(st).await
    }
    .await;
    match result {
        Ok(()) => {
            let _ = st.set_flag("ai_skipped", false).await;
            let _ = st.reload().await;
            Ok(())
        }
        Err(e) => {
            let _ = st.db.setting_put(&kp, prev_path.as_deref().unwrap_or("")).await;
            let _ = st.db.setting_put("ai_provider", prev_provider.as_deref().unwrap_or("")).await;
            let _ = st.db.setting_put(&km, prev_model.as_deref().unwrap_or("")).await;
            let _ = st.reload().await;
            Err(format!("{} didn't work: {e:#}", kind.label()))
        }
    }
}

pub async fn ai_cli(State(st): State<Shared>, Form(f): Form<CliForm>) -> Res<Markup> {
    if st.auth().is_none() {
        return fail(&st, "Create the dashboard password first.").await;
    }
    let kind = kind_of(&f.kind);
    let path = f.path.as_deref().map(str::trim).filter(|p| !p.is_empty()).map(String::from).or_else(|| saved_path(&st, kind)).unwrap_or_default();
    if !path_ok(&path) {
        return fail(&st, "That doesn't look like a valid path.").await;
    }
    match activate(&st, kind, &path).await {
        Ok(()) => Ok(wizard(&st, Some((true, format!("{} connected.", kind.label())))).await),
        Err(m) => fail(&st, m).await,
    }
}

/// The panel for one command-line tool: found? signed in? sign-in in progress.
async fn cli_panel(st: &Shared, kind: Kind, note: Option<String>) -> Markup {
    let key = kind.key();
    let path = saved_path(st, kind);
    let status = match &path { Some(p) => Some(cli_login::status_of(kind, p).await), None => None };
    let installed = status.as_ref().map_or(false, |s| s.version.is_some());
    let signed_in = status.as_ref().map_or(false, |s| s.signed_in);
    let snap = st.login.snapshot().filter(|s| s.kind == kind);
    let active = snap.as_ref().map_or(false, |s| matches!(s.phase, Phase::Starting | Phase::Waiting));
    let (tool, account) = match kind { Kind::Claude => ("Claude Code", "Claude"), Kind::Codex => ("Codex", "ChatGPT") };
    let poll = format!("@get('/setup/cli/status?kind={key}')");
    html! {
        div.stack id=(format!("cli-{key}")) "data-on-interval__duration.2s"=[active.then_some(poll)] {
            @if let Some(n) = &note { div.error { (n) } }
            @if !installed {
                p.muted { (tool) " isn't installed here yet. In Docker it's included automatically. Otherwise install it, or tell us where it is:" }
            } @else {
                p.muted { (tool) " found" @if let Some(v) = status.as_ref().and_then(|s| s.version.clone()) { " (" (v) ")" } ". " @if signed_in { span.ok { "Signed in." } } @else { "Not signed in yet." } }
            }
            @if installed {
                @if let Some(sn) = &snap {
                    @match sn.phase {
                        Phase::Starting => { p.muted { "Starting sign-in…" } }
                        Phase::Waiting => {
                            @if let Some(u) = &sn.url {
                                p { b { "1." } " Open the sign-in page and approve:" }
                                a.btn.full href=(u) target="_blank" rel="noopener noreferrer" { "Open " (account) " sign-in" }
                                @if kind.needs_code() {
                                    form.stack data-on:submit="@post('/setup/cli/code', {contentType: 'form'})" data-indicator:codebusy {
                                        p { b { "2." } " Copy the code it shows and paste it here:" }
                                        input type="hidden" name="kind" value=(key);
                                        input type="text" .secret data-1p-ignore data-lpignore="true" data-form-type="other" name="code" placeholder="Paste the code" autocomplete="off" autocapitalize="off" spellcheck="false" required maxlength="400";
                                        button.btn.full { "Finish sign-in" }
                                    }
                                } @else {
                                    p { b { "2." } " Enter this code there:" }
                                    @if let Some(c) = &sn.device_code { div.devcode { (c) } } @else { p.muted { "(code appears in a moment)" } }
                                    p.muted { "This page continues by itself once you've approved." }
                                }
                            } @else { p.muted { "Waiting for the sign-in link…" } }
                        }
                        Phase::Failed => {
                            div.error { (sn.error.clone().unwrap_or_else(|| "Sign-in failed.".into())) }
                        }
                        Phase::Done => { p.ok { "Signed in." } }
                    }
                    @if active {
                        form data-on:submit="@post('/setup/cli/cancel', {contentType: 'form'})" { input type="hidden" name="kind" value=(key); button.chip { "Cancel" } }
                    }
                }
                @if !active {
                    @if signed_in {
                        form.stack data-on:submit="@post('/setup/ai/cli', {contentType: 'form'})" data-indicator:ubusy {
                            input type="hidden" name="kind" value=(key);
                            button.btn.full { "Use " (tool) }
                            span.muted style="display:none" data-show="$ubusy" { "Testing " (tool) "… this can take a few seconds." }
                        }
                    }
                    form data-on:submit="@post('/setup/cli/login', {contentType: 'form'})" {
                        input type="hidden" name="kind" value=(key);
                        button class=(if signed_in { "chip" } else { "btn full" }) { (if signed_in { "Sign in again" } else { "Sign in with " }) @if !signed_in { (account) } }
                    }
                }
            }
            details open[!installed] {
                summary { "Tool location" }
                form.stack data-on:submit="@post('/setup/ai/cli', {contentType: 'form'})" data-indicator:pbusy {
                    input type="hidden" name="kind" value=(key);
                    input name="path" placeholder=(match kind { Kind::Claude => "claude", Kind::Codex => "codex" }) value=(path.clone().unwrap_or_default()) required maxlength="200";
                    button.btn { "Test and use" }
                }
            }
        }
    }
}

#[derive(Deserialize)]
pub struct KindForm {
    kind: String,
}
#[derive(Deserialize)]
pub struct CodeForm {
    kind: String,
    code: String,
}

fn kind_req(s: &str) -> Option<Kind> {
    Kind::parse(s)
}

pub async fn cli_login(State(st): State<Shared>, Form(f): Form<KindForm>) -> Res<Markup> {
    if st.auth().is_none() {
        return fail(&st, "Create the dashboard password first.").await;
    }
    let Some(kind) = kind_req(&f.kind) else { return fail(&st, "Unknown tool.").await };
    let note = match saved_path(&st, kind) {
        Some(p) => st.login.start(kind, &p).err().map(|e| e.to_string()),
        None => Some("The tool isn't installed.".into()),
    };
    Ok(cli_panel(&st, kind, note).await)
}

pub async fn cli_code(State(st): State<Shared>, Form(f): Form<CodeForm>) -> Res<Markup> {
    if st.auth().is_none() {
        return fail(&st, "Create the dashboard password first.").await;
    }
    let Some(kind) = kind_req(&f.kind) else { return fail(&st, "Unknown tool.").await };
    let note = st.login.submit_code(&f.code).await.err().map(|e| e.to_string());
    Ok(cli_panel(&st, kind, note).await)
}

pub async fn cli_cancel(State(st): State<Shared>, Form(f): Form<KindForm>) -> Res<Markup> {
    let Some(kind) = kind_req(&f.kind) else { return fail(&st, "Unknown tool.").await };
    st.login.clear();
    Ok(cli_panel(&st, kind, None).await)
}

/// Polled while a sign-in is open. When it completes, the tool is tested and switched on in the same step.
pub async fn cli_status(State(st): State<Shared>, Query(f): Query<KindForm>) -> Res<Markup> {
    let Some(kind) = kind_req(&f.kind) else { return fail(&st, "Unknown tool.").await };
    if let Some(sn) = st.login.snapshot().filter(|s| s.kind == kind) {
        if sn.phase == Phase::Done {
            st.login.clear();
            let path = saved_path(&st, kind).unwrap_or_default();
            return match activate(&st, kind, &path).await {
                Ok(()) => Ok(wizard(&st, Some((true, format!("Signed in. {} connected.", kind.label())))).await),
                Err(m) => fail(&st, m).await,
            };
        }
    }
    Ok(cli_panel(&st, kind, None).await)
}
