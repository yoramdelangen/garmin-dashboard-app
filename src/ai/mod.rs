//! Provider-agnostic LLM adapter with tool calling. Switch with AI_PROVIDER=anthropic|openai.
mod anthropic;
mod claude_cli;
pub mod cli_login;
mod codex_cli;
mod openai;

use crate::config::Config;
use anyhow::{bail, Result};
use async_trait::async_trait;
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub args: Value,
}

/// A photo attached to a user message (base64 of the JPEG/PNG/WebP bytes).
#[derive(Clone, Debug)]
pub struct Image {
    pub mime: String,
    pub b64: String,
}

#[derive(Clone, Debug)]
pub enum Msg {
    User(String),
    UserImages { text: String, images: Vec<Image> },
    Assistant { text: String, calls: Vec<ToolCall> },
    ToolResult { id: String, content: String },
}

#[derive(Clone, Debug)]
pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
}

pub struct Reply {
    pub text: String,
    pub calls: Vec<ToolCall>,
}

#[async_trait]
pub trait Llm: Send + Sync {
    async fn complete(&self, system: &str, msgs: &[Msg], tools: &[ToolDef]) -> Result<Reply>;
    /// Models this key can use. Doubles as a free, instant key-validity check.
    async fn list_models(&self) -> Result<Vec<String>>;
}

/// Can this provider look at photos? (The command-line providers get text only.)
pub fn supports_images(provider: &str) -> bool {
    matches!(provider, "anthropic" | "openai")
}

/// Sensible pre-selection from the live model list (the user can change it in Setup).
pub fn pick_default(provider: &str, models: &[String]) -> Option<String> {
    let bad = ["mini", "nano", "preview", "codex", "chat", "audio", "realtime", "transcribe", "tts", "image", "search", "embedding", "moderation", "instruct", "haiku", "opus"];
    let mut ok: Vec<&String> = models.iter().filter(|m| !bad.iter().any(|b| m.contains(b))).collect();
    if provider == "openai" {
        ok.retain(|m| m.starts_with("gpt-"));
        ok.sort_by(|a, b| b.cmp(a)); // newest-looking first
    } else if let Some(m) = ok.iter().find(|m| m.contains("sonnet")) {
        return Some((*m).clone()); // Anthropic lists newest first
    }
    ok.first().map(|m| (*m).clone()).or_else(|| models.first().cloned())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(a: &[&str]) -> Vec<String> { a.iter().map(|s| s.to_string()).collect() }
    #[test]
    fn picks_newest_sonnet_or_full_gpt() {
        assert_eq!(pick_default("anthropic", &v(&["claude-opus-9", "claude-sonnet-9", "claude-sonnet-8", "claude-haiku-9"])).as_deref(), Some("claude-sonnet-9"));
        assert_eq!(pick_default("openai", &v(&["gpt-4.1-mini", "gpt-4.1", "gpt-5", "gpt-5-mini", "o3", "text-embedding-3"])).as_deref(), Some("gpt-5"));
        assert_eq!(pick_default("openai", &v(&[])), None);
        assert_eq!(pick_default("anthropic", &v(&["claude-opus-9"])).as_deref(), Some("claude-opus-9"));
    }
}

pub fn build(cfg: &Config) -> Result<Option<Arc<dyn Llm>>> {
    match cfg.ai_provider.as_deref().unwrap_or("anthropic") {
        "anthropic" => Ok(cfg
            .anthropic_key
            .clone()
            .map(|k| Arc::new(anthropic::Anthropic::new(k, cfg.anthropic_model.clone())) as Arc<dyn Llm>)),
        "openai" => Ok(cfg
            .openai_key
            .clone()
            .map(|k| Arc::new(openai::OpenAi::new(k, cfg.openai_model.clone())) as Arc<dyn Llm>)),
        "claude_cli" => Ok(match (&cfg.claude_cli_path, &cfg.mcp_url, &cfg.mcp_token) {
            (Some(path), Some(url), Some(tok)) => Some(Arc::new(claude_cli::ClaudeCli::new(path.clone(), cfg.claude_cli_model.clone(), url.clone(), tok.clone())) as Arc<dyn Llm>),
            _ => None,
        }),
        "codex_cli" => Ok(match (&cfg.codex_cli_path, &cfg.mcp_url, &cfg.mcp_token) {
            (Some(path), Some(url), Some(tok)) => Some(Arc::new(codex_cli::CodexCli::new(path.clone(), cfg.codex_cli_model.clone(), url.clone(), tok.clone())) as Arc<dyn Llm>),
            _ => None,
        }),
        other => bail!("unknown AI_PROVIDER '{other}' (use anthropic, openai, claude_cli or codex_cli)"),
    }
}

/// Find the Claude Code command-line tool on this machine: CLAUDE_CLI_PATH, then PATH, then common install spots.
pub fn find_claude() -> Option<String> { find_cli("claude", "CLAUDE_CLI_PATH") }

/// Same for the Codex command-line tool.
pub fn find_codex() -> Option<String> { find_cli("codex", "CODEX_CLI_PATH") }

fn find_cli(name: &str, env: &str) -> Option<String> {
    fn is_exec(p: &std::path::Path) -> bool {
        use std::os::unix::fs::PermissionsExt;
        p.is_file() && std::fs::metadata(p).map(|m| m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    if let Ok(p) = std::env::var(env) {
        if is_exec(std::path::Path::new(&p)) { return Some(p); }
    }
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if let Some(h) = std::env::var_os("HOME") {
        let h = std::path::PathBuf::from(h);
        dirs.extend([h.join(".local/bin"), h.join(".claude/local"), h.join(".npm-global/bin")]);
    }
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(std::path::PathBuf::from));
    dirs.into_iter().map(|d| d.join(name)).find(|p| is_exec(p)).map(|p| p.to_string_lossy().into_owned())
}
