use anyhow::Result;
use std::path::{Path, PathBuf};

// NOTE: no `Debug` derive on purpose: this struct holds secrets and must never be printed.
#[derive(Clone)]
pub struct Config {
    pub secrets_dir: PathBuf,
    pub garmin_key: Option<String>,
    pub garmin_base: String,
    pub ai_provider: Option<String>,
    pub anthropic_key: Option<String>,
    pub anthropic_model: Option<String>,
    pub openai_key: Option<String>,
    pub openai_model: Option<String>,
    /// Claude Code CLI as a model provider: path to the `claude` binary, optional model alias.
    pub claude_cli_path: Option<String>,
    pub claude_cli_model: Option<String>,
    pub codex_cli_path: Option<String>,
    pub codex_cli_model: Option<String>,
    /// Where the CLI reaches this app's MCP server, with a per-start internal token (never stored).
    pub mcp_url: Option<String>,
    pub mcp_token: Option<String>,
    pub db_path: PathBuf,
    pub bind: String,
    pub app_user: Option<String>,
    pub app_pass: Option<String>,
}

fn opt(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.trim().is_empty())
}
/// Secret lookup for deployment-level overrides (env / files). Keys entered in the setup wizard are NOT here:
/// they live encrypted in the SQLite database and are overlaid on top by `state::resolve` when no override exists.
///   1. `$NAME_FILE`            -> path to a file containing the secret (Docker/K8s convention)
///   2. `$NAME`                 -> plain env var (dev convenience)
///   3. `$SECRETS_DIR/<name>`   -> plain file override (also holds the vault `master_key`). Default ./secrets
///   4. `/run/secrets/<name>`   -> Docker secret mount (lower-case file name)
fn secret(dir: &Path, name: &str) -> Option<String> {
    let read = |p: &str| std::fs::read_to_string(p).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let Some(path) = opt(&format!("{name}_FILE")) {
        return read(&path);
    }
    if let Some(v) = opt(name) {
        return Some(v);
    }
    let lower = name.to_lowercase();
    read(&dir.join(&lower).to_string_lossy()).or_else(|| read(&format!("/run/secrets/{lower}")))
}

fn or(name: &str, default: &str) -> String {
    opt(name).unwrap_or_else(|| default.to_string())
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let dir = PathBuf::from(or("SECRETS_DIR", "secrets"));
        let dir = dir.as_path();
        Ok(Self {
            secrets_dir: dir.to_path_buf(),
            garmin_key: secret(dir, "GARMIN_PERSONAL_API_KEY"),
            garmin_base: or("GARMIN_BASE_URL", "https://personal.connectapi.garmin.com"),
            ai_provider: opt("AI_PROVIDER"),
            anthropic_key: secret(dir, "ANTHROPIC_API_KEY"),
            anthropic_model: opt("ANTHROPIC_MODEL"),
            openai_key: secret(dir, "OPENAI_API_KEY"),
            openai_model: opt("OPENAI_MODEL"),
            claude_cli_path: opt("CLAUDE_CLI_PATH"),
            claude_cli_model: opt("CLAUDE_CLI_MODEL"),
            codex_cli_path: opt("CODEX_CLI_PATH"),
            codex_cli_model: opt("CODEX_CLI_MODEL"),
            mcp_url: None,
            mcp_token: None,
            db_path: PathBuf::from(or("DB_PATH", "data/coach.db")),
            bind: or("BIND_ADDR", "0.0.0.0:3000"),
            app_pass: secret(dir, "APP_PASS"),
            app_user: opt("APP_USER"),
        })
    }
}

#[cfg(test)]
impl Config {
    pub fn test_default() -> Self {
        Self {
            secrets_dir: PathBuf::from("secrets"), garmin_key: None, garmin_base: String::new(), ai_provider: None,
            anthropic_key: None, anthropic_model: None, openai_key: None, openai_model: None,
            claude_cli_path: None, claude_cli_model: None, codex_cli_path: None, codex_cli_model: None, mcp_url: None, mcp_token: None,
            db_path: PathBuf::from("test.db"), bind: String::new(), app_user: None, app_pass: None,
        }
    }
}
