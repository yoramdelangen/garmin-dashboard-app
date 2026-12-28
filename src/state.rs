use crate::{ai::{self, Llm}, config::Config, db::Db, garmin::Garmin, secrets, vault::Vault};
use anyhow::{bail, Result};
use std::sync::{Arc, RwLock};

#[derive(Clone, Copy, Default)]
struct Flags {
    onboarded: bool,
    ai_skipped: bool,
    /// A dashboard password is stored but can't be decrypted (master key lost/changed): fail CLOSED.
    locked: bool,
}

/// Per-process secret the Claude Code CLI presents to /mcp. Generated once, never stored.
static INTERNAL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
pub fn internal_token() -> String {
    INTERNAL.get_or_init(|| {
        let mut b = [0u8; 24];
        getrandom::getrandom(&mut b).expect("rng");
        b.iter().map(|x| format!("{x:02x}")).collect()
    }).clone()
}

struct Runtime {
    cfg: Config,
    flags: Flags,
    garmin: Arc<Garmin>,
    llm: Option<Arc<dyn Llm>>,
    summary_llm: Option<Arc<dyn Llm>>,
}

/// Deployment overrides (env / files) win; otherwise secrets are decrypted from the database.
pub async fn resolve(mut cfg: Config, db: &Db, vault: &Vault) -> Result<Config> {
    for (name, slot) in [
        ("garmin_personal_api_key", &mut cfg.garmin_key),
        ("anthropic_api_key", &mut cfg.anthropic_key),
        ("openai_api_key", &mut cfg.openai_key),
        ("app_pass", &mut cfg.app_pass),
    ] {
        if slot.is_none() {
            if let Some(blob) = db.secret_get(name).await? {
                match vault.open(name, &blob) {
                    Ok(v) => *slot = Some(v),
                    Err(e) => tracing::warn!("cannot decrypt stored secret '{name}': {e:#} (re-enter it on the Setup page)"),
                }
            }
        }
    }
    if cfg.ai_provider.is_none() {
        cfg.ai_provider = db.setting_get("ai_provider").await?.filter(|p| !p.is_empty());
    }
    if cfg.anthropic_model.is_none() {
        cfg.anthropic_model = db.setting_get("anthropic_model").await?.filter(|m| !m.is_empty());
    }
    if cfg.openai_model.is_none() {
        cfg.openai_model = db.setting_get("openai_model").await?.filter(|m| !m.is_empty());
    }
    if cfg.claude_cli_path.is_none() {
        cfg.claude_cli_path = db.setting_get("claude_cli_path").await?.filter(|m| !m.is_empty());
    }
    if cfg.claude_cli_model.is_none() {
        cfg.claude_cli_model = db.setting_get("claude_cli_model").await?.filter(|m| !m.is_empty());
    }
    if cfg.codex_cli_path.is_none() {
        cfg.codex_cli_path = db.setting_get("codex_cli_path").await?.filter(|m| !m.is_empty());
    }
    if cfg.codex_cli_model.is_none() {
        cfg.codex_cli_model = db.setting_get("codex_cli_model").await?.filter(|m| !m.is_empty());
    }
    // The chosen command-line tool is used from where it is installed even if no path was saved yet.
    if cfg.ai_provider.as_deref() == Some("claude_cli") && cfg.claude_cli_path.is_none() { cfg.claude_cli_path = ai::find_claude(); }
    if cfg.ai_provider.as_deref() == Some("codex_cli") && cfg.codex_cli_path.is_none() { cfg.codex_cli_path = ai::find_codex(); }
    // No AI chosen yet and no API key: use the Claude Code command-line tool if it is on this machine
    // (in memory only; the user can still pick another provider, or skip AI, in setup).
    if cfg.ai_provider.is_none() && cfg.anthropic_key.is_none() && cfg.openai_key.is_none()
        && db.setting_get("ai_skipped").await?.as_deref() != Some("1")
    {
        if let Some(path) = cfg.claude_cli_path.clone().or_else(ai::find_claude) {
            cfg.ai_provider = Some("claude_cli".into());
            cfg.claude_cli_path = Some(path);
        } else if let Some(path) = cfg.codex_cli_path.clone().or_else(ai::find_codex) {
            cfg.ai_provider = Some("codex_cli".into());
            cfg.codex_cli_path = Some(path);
        }
    }
    if cfg.app_user.is_none() && cfg.app_pass.is_some() {
        cfg.app_user = Some("coach".into());
    }
    Ok(cfg)
}

/// Shared app state. Garmin/AI/auth settings can change at runtime (setup wizard) via `reload()`.
pub struct AppState {
    pub db: Db,
    vault: Vault,
    rt: RwLock<Runtime>,
    /// Command-line AI sign-in in progress (kept alive while the person approves it in their browser).
    pub login: ai::cli_login::Login,
    /// Coach answers being written in the background, per chat.
    pub chats: crate::chatrun::Hub,
}
pub type Shared = Arc<AppState>;

async fn build(db: &Db, vault: &Vault) -> Result<Runtime> {
    let mut cfg = resolve(Config::from_env()?, db, vault).await?;
    // The Claude Code CLI talks to this app's MCP server on localhost with a token that only lives in memory.
    let port = cfg.bind.rsplit(':').next().unwrap_or("3000").to_string();
    cfg.mcp_url = Some(format!("http://127.0.0.1:{port}/mcp"));
    cfg.mcp_token = Some(internal_token());
    let locked = cfg.app_pass.is_none() && db.secret_get("app_pass").await?.is_some();
    let flags = Flags {
        locked,
        onboarded: db.setting_get("onboarded").await?.as_deref() == Some("1"),
        ai_skipped: db.setting_get("ai_skipped").await?.as_deref() == Some("1"),
    };
    // Summaries may use their own (cheaper) model: setting `summary_model`, same provider and key.
    let llm = ai::build(&cfg)?;
    let summary_llm = match db.setting_get("summary_model").await?.filter(|m| !m.is_empty()) {
        Some(m) if llm.is_some() => {
            let mut c2 = cfg.clone();
            match c2.ai_provider.as_deref() { Some("openai") => c2.openai_model = Some(m), Some("claude_cli") => c2.claude_cli_model = Some(m), Some("codex_cli") => c2.codex_cli_model = Some(m), _ => c2.anthropic_model = Some(m) }
            ai::build(&c2)?
        }
        _ => llm.clone(),
    };
    Ok(Runtime { garmin: Arc::new(Garmin::new(&cfg)), llm, summary_llm, cfg, flags })
}

impl AppState {
    pub async fn load(db: Db, vault: Vault) -> Result<Self> {
        let rt = build(&db, &vault).await?;
        Ok(Self { db, vault, rt: RwLock::new(rt), login: Default::default(), chats: Default::default() })
    }
    pub fn cfg(&self) -> Config {
        self.rt.read().unwrap().cfg.clone()
    }
    pub fn garmin(&self) -> Arc<Garmin> {
        self.rt.read().unwrap().garmin.clone()
    }
    pub fn llm(&self) -> Option<Arc<dyn Llm>> {
        self.rt.read().unwrap().llm.clone()
    }
    pub fn summary_llm(&self) -> Option<Arc<dyn Llm>> {
        self.rt.read().unwrap().summary_llm.clone()
    }
    pub fn auth(&self) -> Option<(String, String)> {
        let rt = self.rt.read().unwrap();
        Some((rt.cfg.app_user.clone()?, rt.cfg.app_pass.clone()?))
    }
    /// Cached flags: "onboarded", "ai_skipped".
    pub fn marker(&self, name: &str) -> bool {
        let f = self.rt.read().unwrap().flags;
        match name {
            "onboarded" => f.onboarded,
            "ai_skipped" => f.ai_skipped,
            "locked" => f.locked,
            _ => false,
        }
    }
    /// Re-read settings + decrypt secrets, rebuild the Garmin and AI clients.
    pub async fn reload(&self) -> Result<()> {
        let rt = build(&self.db, &self.vault).await?;
        *self.rt.write().unwrap() = rt;
        Ok(())
    }
    /// Encrypt and store a secret (caller reloads afterwards).
    pub async fn put_secret(&self, name: &str, value: &str) -> Result<()> {
        secrets::check_name(name)?;
        let value = secrets::check_value(value)?;
        let blob = self.vault.seal(name, value)?;
        if blob.is_empty() {
            bail!("seal failed");
        }
        self.db.secret_put(name, &blob).await
    }
    /// Decrypt a stored secret blob (used for the MCP token check).
    pub fn open_secret(&self, name: &str, blob: &str) -> Option<String> {
        self.vault.open(name, blob).ok()
    }
    /// VAPID key for web push: created on first use, stored encrypted.
    pub async fn vapid(&self) -> Result<crate::push::Vapid> {
        if let Some(blob) = self.db.secret_get("vapid_private").await? {
            let plain = self.vault.open("vapid_private", &blob).map_err(|_| anyhow::anyhow!("cannot decrypt the push key"))?;
            return crate::push::Vapid::from_b64(&plain);
        }
        let v = crate::push::Vapid::generate();
        self.put_secret("vapid_private", &v.private_b64()).await?;
        Ok(v)
    }
    /// Add an inbox notice and, if the user turned that kind on, push it to their devices.
    pub async fn notify(&self, kind: &str, title: &str, body: &str, href: &str) -> Result<()> {
        self.db.notice_add(kind, title, body, href).await?;
        let (key, default_on) = match kind {
            "summary" | "reflection" => ("notify_morning", true),
            "recommendation" => ("notify_reco", true),
            "gear" | "goal" => ("notify_gear", false),
            _ => ("", true),
        };
        let on = if key.is_empty() { default_on } else { self.db.setting_get(key).await?.map(|v| v == "1").unwrap_or(default_on) };
        if on { self.push_all(title, body, href).await; }
        Ok(())
    }
    /// Best effort: failures are logged, dead subscriptions removed.
    pub async fn push_all(&self, title: &str, body: &str, href: &str) -> usize {
        let Ok(subs) = self.db.push_all().await else { return 0 };
        if subs.is_empty() { return 0; }
        let Ok(vapid) = self.vapid().await else { return 0 };
        let payload = serde_json::json!({"title": title, "body": body.chars().take(180).collect::<String>(), "href": href}).to_string();
        let http = reqwest::Client::new();
        let mut sent = 0;
        for s in subs {
            let (e, k, a) = (s["endpoint"].as_str().unwrap_or(""), s["p256dh"].as_str().unwrap_or(""), s["auth"].as_str().unwrap_or(""));
            match crate::push::send(&http, &vapid, e, k, a, payload.as_bytes()).await {
                crate::push::Outcome::Sent => sent += 1,
                crate::push::Outcome::Gone => { let _ = self.db.push_del(e).await; }
                crate::push::Outcome::Failed(m) => tracing::warn!("push failed: {m}"),
            }
        }
        sent
    }
    pub async fn set_flag(&self, name: &str, on: bool) -> Result<()> {
        self.db.setting_put(name, if on { "1" } else { "0" }).await
    }
}
