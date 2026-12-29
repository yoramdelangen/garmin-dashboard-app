//! Organising chats: names, pins, tags with context, and the list of chats
//! (a second sidebar on desktop, the /sessions page on phones and tablets).
use super::pages::{header, pill, s};
use super::pages2::{clean, urlenc};
use super::{views::layout, Res};
use crate::{db::TAG_COLORS, state::Shared};
use axum::{
    extract::{Form, Path, Query, State},
    response::Redirect,
};
use maud::{html, Markup};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Deserialize)]
pub struct ListQ {
    pub tag: Option<i64>,
    pub bg: Option<String>,
}

fn color(c: &str) -> &'static str {
    TAG_COLORS.iter().copied().find(|x| *x == c).unwrap_or("teal")
}

fn tag_pill(t: &Value) -> Markup {
    html! { span class=(format!("tagp c-{}", color(s(t, "color")))) { (s(t, "name")) } }
}

/// Only our own chat pages are valid places to go back to after pinning.
fn safe_next(n: Option<&str>) -> String {
    match n {
        Some(p) if p.starts_with("/session") && p.len() < 80 && p.chars().all(|c| c.is_ascii_alphanumeric() || "/?=&_-".contains(c)) => p.to_string(),
        _ => "/sessions".to_string(),
    }
}

const PIN: &str = "<path d=\"M12 17v5M9 3h6l-1 6 3 3v2H7v-2l3-3-1-6z\"/>";

/// The list of chats: new chat, tag filter, pinned first. `base` is the page it sits on (for the filter links).
pub(super) async fn sess_list(st: &Shared, active: Option<i64>, tag: Option<i64>, bg: bool, base: &str) -> anyhow::Result<Markup> {
    let list = st.db.session_list(bg, tag).await?;
    let tags = st.db.tags().await?;
    let mut mine: HashMap<i64, Vec<Value>> = HashMap::new();
    for l in st.db.session_tags_all().await? {
        mine.entry(l["session_id"].as_i64().unwrap_or(0)).or_default().push(l);
    }
    let next = match tag { Some(t) => format!("{base}?tag={t}"), None => base.to_string() };
    let (pinned, rest): (Vec<&Value>, Vec<&Value>) = list.iter().partition(|x| x["pinned"].as_i64() == Some(1));
    let item = |x: &Value| {
        let id = x["id"].as_i64().unwrap_or(0);
        let on = x["pinned"].as_i64() == Some(1);
        let when = s(x, "last").get(..10).filter(|d| !d.is_empty()).or_else(|| s(x, "created").get(..10)).unwrap_or("");
        html! {
            div class=(if active == Some(id) { "srow on" } else { "srow" }) {
                a.smain href=(format!("/session/{id}")) {
                    span.st { (s(x, "title")) }
                    span.sm { (when) @if x["background"].as_i64() == Some(1) { " " (pill("Background", "mute")) }
                        @for t in mine.get(&id).into_iter().flatten() { " " (tag_pill(t)) } }
                }
                form method="post" action=(format!("/session/{id}/pin")) {
                    input type="hidden" name="next" value=(next);
                    button.pinbtn type="submit" aria-pressed=(if on { "true" } else { "false" }) aria-label=(if on { "Unpin chat" } else { "Pin chat" }) title=(if on { "Unpin" } else { "Pin to the top" }) {
                        svg viewBox="0 0 24 24" fill=(if on { "currentColor" } else { "none" }) stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" { (maud::PreEscaped(PIN)) }
                    }
                }
                details.rowmenu {
                    summary.pinbtn aria-label="More for this chat" title="More" { svg viewBox="0 0 24 24" fill="currentColor" { circle cx="5" cy="12" r="1.8" {} circle cx="12" cy="12" r="1.8" {} circle cx="19" cy="12" r="1.8" {} } }
                    div.menu role="menu" {
                        a role="menuitem" href=(format!("/session/{id}")) { "Open" }
                        form method="post" action=(format!("/session/{id}/pin")) { input type="hidden" name="next" value=(next); button role="menuitem" { @if on { "Unpin" } @else { "Pin to the top" } } }
                        form method="post" action=(format!("/session/{id}/delete")) data-confirm="Delete this chat and its messages? This cannot be undone." {
                            input type="hidden" name="next" value=(next);
                            button.danger role="menuitem" { "Delete chat" }
                        }
                    }
                }
            }
        }
    };
    Ok(html! {
        div.sesspanel {
            form.newchat method="post" action="/session/start" {
                input name="title" placeholder="New chat name…" maxlength="80" aria-label="Name of the new chat" autocomplete="off";
                button.btn { "New" }
            }
            div.chips {
                a class=(if tag.is_none() { "chip on" } else { "chip" }) href=(base) { "All" }
                @for t in &tags {
                    a class=(if tag == t["id"].as_i64() { "chip on" } else { "chip" }) href=(format!("{base}?tag={}", t["id"])) { (s(t, "name")) }
                }
                a.chip href="/tags" { @if tags.is_empty() { "Add tags" } @else { "Tags…" } }
            }
            @if !pinned.is_empty() { p.label { "Pinned" } @for x in &pinned { (item(x)) } }
            @if !pinned.is_empty() && !rest.is_empty() { p.label { "Chats" } }
            @for x in &rest { (item(x)) }
            @if list.is_empty() { p.muted { @if tag.is_some() { "No chats with this tag yet." } @else { "No chats yet." } } }
            p.muted style="font-size:.8rem" { a href=(if bg { base.to_string() } else { format!("{base}?bg=1") }) { @if bg { "Hide automatic chats" } @else { "Show automatic chats" } } }
        }
    })
}

pub async fn sessions(State(st): State<Shared>, Query(q): Query<ListQ>) -> Res<Markup> {
    let bg = q.bg.is_some();
    let panel = sess_list(&st, None, q.tag, bg, "/sessions").await?;
    Ok(layout("Sessions", "coach", html! {
        aside.sesslist aria-label="Chats" { h2 style="margin-top:0" { "Chats" } (panel.clone()) }
        div.sess-mobile { (header("Chats", "Pin, name and tag your chats with the coach", Some("/coach"))) (panel) }
        div.sess-hint { (header("Coach", "Pick a chat on the left, or start a new one", None)) }
    }))
}

#[derive(Deserialize)]
pub struct StartForm {
    title: Option<String>,
}
pub async fn session_start(State(st): State<Shared>, Form(f): Form<StartForm>) -> Res<Redirect> {
    let t = clean(f.title.as_deref().unwrap_or(""), 80);
    let id = st.db.session_new(if t.is_empty() { "New chat" } else { &t }, false).await?;
    Ok(Redirect::to(&format!("/session/{id}")))
}

#[derive(Deserialize)]
pub struct RenameForm {
    title: String,
}
pub async fn session_rename(State(st): State<Shared>, Path(id): Path<i64>, Form(f): Form<RenameForm>) -> Res<Redirect> {
    let t = clean(&f.title, 80);
    if !t.is_empty() {
        st.db.session_rename(id, &t).await?;
    }
    Ok(Redirect::to(&format!("/session/{id}")))
}

#[derive(Deserialize)]
pub struct PinForm {
    next: Option<String>,
}
pub async fn session_pin(State(st): State<Shared>, Path(id): Path<i64>, Form(f): Form<PinForm>) -> Res<Redirect> {
    if st.db.session_get(id).await?.is_some() {
        let now = st.db.session_pinned(id).await?;
        st.db.session_pin(id, !now).await?;
    }
    Ok(Redirect::to(&safe_next(f.next.as_deref())))
}

pub async fn session_delete(State(st): State<Shared>, Path(id): Path<i64>, Form(f): Form<PinForm>) -> Res<Redirect> {
    st.db.session_delete(id).await?;
    st.chats.forget(id);
    let n = safe_next(f.next.as_deref());
    // leaving the page of the chat that was just deleted: go to the list instead
    Ok(Redirect::to(if n == format!("/session/{id}") || n.starts_with(&format!("/session/{id}?")) { "/sessions" } else { &n }))
}

#[derive(Deserialize)]
pub struct TagAddForm {
    tag_id: Option<String>,
    new_name: Option<String>,
    color: Option<String>,
}
pub async fn session_tag_add(State(st): State<Shared>, Path(id): Path<i64>, Form(f): Form<TagAddForm>) -> Res<Redirect> {
    let back = format!("/session/{id}");
    let name = clean(f.new_name.as_deref().unwrap_or(""), 30);
    let tag = if !name.is_empty() {
        match st.db.tag_ensure(&name, color(f.color.as_deref().unwrap_or("teal"))).await {
            Ok(t) => Some(t),
            Err(e) => return Ok(Redirect::to(&format!("{back}?err={}", urlenc(&format!("{e:#}"))))),
        }
    } else {
        f.tag_id.as_deref().and_then(|t| t.parse::<i64>().ok())
    };
    if let Some(t) = tag {
        st.db.session_tag_set(id, t, true).await?;
    }
    Ok(Redirect::to(&back))
}

#[derive(Deserialize)]
pub struct TagIdForm {
    tag_id: i64,
}
pub async fn session_tag_remove(State(st): State<Shared>, Path(id): Path<i64>, Form(f): Form<TagIdForm>) -> Res<Redirect> {
    st.db.session_tag_set(id, f.tag_id, false).await?;
    Ok(Redirect::to(&format!("/session/{id}")))
}

/// Pills under the title, and the "Name, pin and tags" panel of one chat.
pub(super) async fn session_tools(st: &Shared, id: i64, title: &str, err: Option<&str>) -> anyhow::Result<(Markup, Markup)> {
    let mine = st.db.session_tags(id).await?;
    let all = st.db.tags().await?;
    let pinned = st.db.session_pinned(id).await?;
    let free: Vec<&Value> = all.iter().filter(|t| !mine.iter().any(|m| m["id"] == t["id"])).collect();
    let pills = html! {
        @if pinned || !mine.is_empty() {
            div.tagrow { @if pinned { span.tagp.c-gray { "Pinned" } } @for t in &mine { (tag_pill(t)) } }
        }
    };
    let panel = html! {
        details.card.tools open[err.is_some()] {
            summary { "Name, pin and tags" }
            @if let Some(e) = err { div.error { (clean(e, 200)) } }
            form.row method="post" action=(format!("/session/{id}/rename")) {
                input name="title" value=(title) maxlength="80" required aria-label="Chat name";
                button.btn.ghost { "Rename" }
            }
            form method="post" action=(format!("/session/{id}/pin")) {
                input type="hidden" name="next" value=(format!("/session/{id}"));
                button.btn.ghost.full { (if pinned { "Unpin this chat" } else { "Pin this chat to the top" }) }
            }
            p.label { "Tags on this chat" }
            @if mine.is_empty() { p.muted { "None yet. Tags group chats, and each tag can carry context the coach reads here." } }
            @for t in &mine {
                div.tagline {
                    (tag_pill(t))
                    @if !s(t, "context").is_empty() { span.muted { "has context" } }
                    form method="post" action=(format!("/session/{id}/untag")) { input type="hidden" name="tag_id" value=(t["id"]); button.chip aria-label=(format!("Remove tag {}", s(t, "name"))) { "Remove" } }
                }
            }
            @if !free.is_empty() {
                form.row method="post" action=(format!("/session/{id}/tag")) {
                    select name="tag_id" aria-label="Existing tag" { @for t in &free { option value=(t["id"]) { (s(t, "name")) } } }
                    button.btn.ghost { "Add" }
                }
            }
            form.stack method="post" action=(format!("/session/{id}/tag")) {
                div.row {
                    input name="new_name" placeholder="New tag, e.g. Marathon" maxlength="30" required aria-label="New tag name";
                    select name="color" aria-label="Colour" style="max-width:110px" { @for c in TAG_COLORS { option value=(c) { (c) } } }
                }
                button.btn.ghost.full { "Create and add" }
            }
            p.muted { a href="/tags" { "Manage tags and their context" } }
        }
    };
    Ok((pills, panel))
}

// ------------------------------------------------------------------ the tags page
#[derive(Deserialize)]
pub struct Flash {
    err: Option<String>,
    ok: Option<String>,
}
pub async fn tags_page(State(st): State<Shared>, Query(fl): Query<Flash>) -> Res<Markup> {
    let tags = st.db.tags().await?;
    let panel = sess_list(&st, None, None, false, "/sessions").await?;
    Ok(layout("Tags", "coach", html! {
        aside.sesslist aria-label="Chats" { h2 style="margin-top:0" { "Chats" } (panel) }
        (header("Tags", "Label chats and give the coach background for each label", Some("/sessions")))
        @if let Some(e) = &fl.err { div.error { (clean(e, 200)) } }
        @if let Some(o) = &fl.ok { div.toast { (clean(o, 200)) } }
        p.muted { "A chat can have several tags. In every chat the coach reads the context of all its tags, so you can combine them, for example " b { "Marathon" } " plus " b { "Left calf" } "." }
        form.card.stack method="post" action="/tags" {
            b { "New tag" }
            div.row {
                input name="name" placeholder="Name" maxlength="30" required aria-label="Tag name";
                select name="color" aria-label="Colour" style="max-width:110px" { @for c in TAG_COLORS { option value=(c) { (c) } } }
            }
            textarea name="context" rows="3" maxlength="2000" placeholder="Context for the coach (optional), e.g. Goal: sub 3:30 in April. I can train 5 days a week, mornings only." {}
            button.btn.full { "Create tag" }
        }
        @for t in &tags {
            @let id = t["id"].as_i64().unwrap_or(0);
            details.card.tagcard {
                summary { (tag_pill(t)) " " span.muted { (t["chats"]) " chat" @if t["chats"].as_i64() != Some(1) { "s" } } }
                form.stack method="post" action=(format!("/tags/{id}")) {
                    div.row {
                        input name="name" value=(s(t, "name")) maxlength="30" required aria-label="Tag name";
                        select name="color" aria-label="Colour" style="max-width:110px" { @for c in TAG_COLORS { option value=(c) selected[c == s(t, "color")] { (c) } } }
                    }
                    label.f { "Context the coach reads in chats with this tag"
                        textarea name="context" rows="5" maxlength="2000" { (s(t, "context")) }
                    }
                    button.btn.full { "Save" }
                }
                form method="post" action=(format!("/tags/{id}/delete")) { button.btn.ghost.full { "Delete tag (chats stay)" } }
            }
        }
        @if tags.is_empty() { p.muted { "No tags yet." } }
    }))
}

#[derive(Deserialize)]
pub struct TagForm {
    name: String,
    color: Option<String>,
    context: Option<String>,
}
pub async fn tag_create(State(st): State<Shared>, Form(f): Form<TagForm>) -> Res<Redirect> {
    let r = async {
        let id = st.db.tag_ensure(&clean(&f.name, 30), color(f.color.as_deref().unwrap_or("teal"))).await?;
        if let Some(c) = f.context.as_deref().filter(|c| !c.trim().is_empty()) {
            let t = st.db.tag_get(id).await?.unwrap_or_default();
            st.db.tag_update(id, s(&t, "name"), s(&t, "color"), c).await?;
        }
        anyhow::Ok(())
    }
    .await;
    Ok(Redirect::to(&match r {
        Ok(()) => format!("/tags?ok={}", urlenc("Tag saved.")),
        Err(e) => format!("/tags?err={}", urlenc(&format!("{e:#}"))),
    }))
}
pub async fn tag_update(State(st): State<Shared>, Path(id): Path<i64>, Form(f): Form<TagForm>) -> Res<Redirect> {
    let r = st.db.tag_update(id, &clean(&f.name, 30), color(f.color.as_deref().unwrap_or("teal")), f.context.as_deref().unwrap_or("")).await;
    Ok(Redirect::to(&match r {
        Ok(()) => format!("/tags?ok={}", urlenc("Saved.")),
        Err(e) => format!("/tags?err={}", urlenc(&format!("{e:#}"))),
    }))
}
pub async fn tag_delete(State(st): State<Shared>, Path(id): Path<i64>) -> Res<Redirect> {
    st.db.tag_delete(id).await?;
    Ok(Redirect::to(&format!("/tags?ok={}", urlenc("Tag deleted."))))
}
