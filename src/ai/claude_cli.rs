//! Claude Code (command-line tool) as a model provider. We never bundle it: you install it yourself
//! (download from GitHub / the official installer) and sign in once. The CLI reaches this app's own MCP server
//! with a per-start internal token, so it uses the same tools as every other model, and nothing else
//! (built-in file and shell tools are switched off).
use super::*;
use serde_json::json;
use std::time::Duration;
use tokio::{io::AsyncReadExt, process::Command};

pub struct ClaudeCli {
    path: String,
    model: Option<String>,
    mcp_url: String,
    mcp_token: String,
}

impl ClaudeCli {
    pub fn new(path: String, model: Option<String>, mcp_url: String, mcp_token: String) -> Self {
        Self { path, model, mcp_url, mcp_token }
    }

    /// Flatten the conversation into one prompt (the CLI runs its own tool loop through MCP).
    fn prompt(system: &str, msgs: &[Msg]) -> String {
        let mut p = format!("{system}\n\nConversation so far:\n");
        for m in msgs {
            match m {
                Msg::User(t) => p.push_str(&format!("User: {t}\n")),
                Msg::UserImages { text, images } => p.push_str(&format!("User: {text} [{} photo(s) attached; you cannot see photos with this provider, say so if they matter]\n", images.len())),
                Msg::Assistant { text, .. } if !text.is_empty() => p.push_str(&format!("Coach: {text}\n")),
                _ => {}
            }
        }
        p.push_str("\nAnswer the last user message as the coach. Use the coach tools to fetch data; never invent numbers.");
        p
    }
}

#[async_trait]
impl Llm for ClaudeCli {
    async fn list_models(&self) -> Result<Vec<String>> {
        let out = Command::new(&self.path).arg("--version").output().await.map_err(|e| anyhow::anyhow!("cannot run '{}': {e}", self.path))?;
        if !out.status.success() {
            bail!("'{} --version' failed", self.path);
        }
        // The CLI accepts these aliases for --model.
        Ok(vec!["sonnet".into(), "opus".into(), "haiku".into()])
    }

    async fn complete(&self, system: &str, msgs: &[Msg], _tools: &[ToolDef]) -> Result<Reply> {
        let cfg = json!({"mcpServers": {"coach": {"type": "http", "url": self.mcp_url, "headers": {"Authorization": format!("Bearer {}", self.mcp_token)}}}});
        let mut cmd = Command::new(&self.path);
        cmd.arg("-p").arg(Self::prompt(system, msgs))
            .args(["--output-format", "json", "--strict-mcp-config", "--tools", "", "--allowedTools", "mcp__coach", "--max-turns", "8"])
            .arg("--mcp-config").arg(cfg.to_string());
        if let Some(m) = &self.model {
            cmd.args(["--model", m]);
        }
        cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
        let mut child = cmd.spawn().map_err(|e| anyhow::anyhow!("cannot run '{}': {e}", self.path))?;
        let mut out = child.stdout.take().ok_or_else(|| anyhow::anyhow!("no stdout"))?;
        let mut err = child.stderr.take().ok_or_else(|| anyhow::anyhow!("no stderr"))?;
        let run = async {
            let (mut o, mut e) = (String::new(), String::new());
            let (_, _) = tokio::join!(out.read_to_string(&mut o), err.read_to_string(&mut e));
            let status = child.wait().await?;
            anyhow::Ok((status, o, e))
        };
        let (status, o, e) = tokio::time::timeout(Duration::from_secs(300), run).await.map_err(|_| anyhow::anyhow!("claude CLI timed out"))??;
        if !status.success() {
            bail!("claude CLI failed: {}", e.trim().chars().take(300).collect::<String>());
        }
        let v: Value = serde_json::from_str(o.trim()).map_err(|_| anyhow::anyhow!("claude CLI returned something unexpected"))?;
        if v["is_error"].as_bool() == Some(true) {
            bail!("claude CLI: {}", v["result"].as_str().unwrap_or("error"));
        }
        Ok(Reply { text: v["result"].as_str().unwrap_or("").to_string(), calls: vec![] })
    }
}
