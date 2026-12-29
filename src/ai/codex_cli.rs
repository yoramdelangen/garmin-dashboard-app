//! Codex (OpenAI's command-line tool) as a model provider, using the person's ChatGPT sign-in (or API key
//! configured in the tool itself). Like the Claude Code provider it reaches this app's own MCP server with a
//! per-start internal token and nothing else: shell, file-patch, web search and plugins are switched off and
//! the sandbox is read-only. The token goes in an environment variable, not on the command line.
use super::*;
use std::time::Duration;
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, process::Command};

pub struct CodexCli {
    path: String,
    model: Option<String>,
    mcp_url: String,
    mcp_token: String,
}

impl CodexCli {
    pub fn new(path: String, model: Option<String>, mcp_url: String, mcp_token: String) -> Self {
        Self { path, model, mcp_url, mcp_token }
    }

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
        p.push_str("\nAnswer the last user message as the coach. Use the `coach` MCP tools to fetch data; never invent numbers. Do not run commands or edit files.");
        p
    }

    /// Arguments after `exec` (kept separate so they can be tested).
    pub fn args(&self) -> Vec<String> {
        let mut a: Vec<String> = ["exec", "--skip-git-repo-check", "--ephemeral", "--sandbox", "read-only", "--color", "never"].map(String::from).to_vec();
        for f in ["shell_tool", "unified_exec", "apps", "plugins", "view_image", "image_generation", "goals", "hooks"] {
            a.extend(["--disable".into(), f.into()]);
        }
        a.extend(["--web-search".into(), "disabled".into()]);
        a.extend(["-c".into(), "approval_policy=\"never\"".into()]);
        a.extend(["-c".into(), format!("mcp_servers.coach.url={}", toml_str(&self.mcp_url))]);
        a.extend(["-c".into(), "mcp_servers.coach.bearer_token_env_var=\"COACH_MCP_TOKEN\"".into()]);
        // Headless runs cannot answer approval prompts: allow this one (local, read-and-recommend) server's tools.
        a.extend(["-c".into(), "mcp_servers.coach.default_tools_approval_mode=\"approve\"".into()]);
        if let Some(m) = self.model.as_ref().filter(|m| !m.is_empty()) {
            a.extend(["-m".into(), m.clone()]);
        }
        a.push("-".into()); // prompt from stdin
        a
    }
}

fn toml_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Model slugs the installed tool offers (offline catalog), best first. Empty = use the tool's own default.
pub fn parse_models(json: &str) -> Vec<String> {
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    v["models"].as_array().map(|a| {
        a.iter().filter(|m| m["visibility"].as_str().map_or(true, |x| x == "list")).filter_map(|m| m["slug"].as_str().map(String::from)).collect()
    }).unwrap_or_default()
}

#[async_trait]
impl Llm for CodexCli {
    async fn list_models(&self) -> Result<Vec<String>> {
        let ver = Command::new(&self.path).arg("--version").output().await.map_err(|e| anyhow::anyhow!("cannot run '{}': {e}", self.path))?;
        if !ver.status.success() {
            bail!("'{} --version' failed", self.path);
        }
        let out = Command::new(&self.path).args(["debug", "models"]).stdin(std::process::Stdio::null()).output().await;
        Ok(match out {
            Ok(o) if o.status.success() => parse_models(&String::from_utf8_lossy(&o.stdout)),
            _ => vec![],
        })
    }

    async fn complete(&self, system: &str, msgs: &[Msg], _tools: &[ToolDef]) -> Result<Reply> {
        let mut cmd = Command::new(&self.path);
        cmd.args(self.args()).env("COACH_MCP_TOKEN", &self.mcp_token).env("NO_COLOR", "1")
            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
        let mut child = cmd.spawn().map_err(|e| anyhow::anyhow!("cannot run '{}': {e}", self.path))?;
        let mut stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("no stdin"))?;
        let mut out = child.stdout.take().ok_or_else(|| anyhow::anyhow!("no stdout"))?;
        let mut err = child.stderr.take().ok_or_else(|| anyhow::anyhow!("no stderr"))?;
        let prompt = Self::prompt(system, msgs);
        let run = async {
            let (mut o, mut e) = (String::new(), String::new());
            let w = async { stdin.write_all(prompt.as_bytes()).await.ok(); drop(stdin); };
            let (_, _, _) = tokio::join!(w, out.read_to_string(&mut o), err.read_to_string(&mut e));
            let status = child.wait().await?;
            anyhow::Ok((status, o, e))
        };
        let (status, o, e) = tokio::time::timeout(Duration::from_secs(300), run).await.map_err(|_| anyhow::anyhow!("codex CLI timed out"))??;
        if !status.success() {
            let tail: String = e.trim().lines().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" ");
            let hint = if tail.to_lowercase().contains("login") || tail.to_lowercase().contains("auth") { " (sign in again in Settings)" } else { "" };
            bail!("codex CLI failed: {}{hint}", tail.chars().take(300).collect::<String>());
        }
        let text = o.trim().to_string();
        if text.is_empty() {
            bail!("codex CLI returned no answer");
        }
        Ok(Reply { text, calls: vec![] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn builds_locked_down_args_and_parses_models() {
        let c = CodexCli::new("codex".into(), Some("gpt-x".into()), "http://127.0.0.1:3000/mcp".into(), "secret-token".into());
        let a = c.args();
        let j = a.join(" ");
        assert!(a[0] == "exec" && a.last().unwrap() == "-");
        assert!(j.contains("--sandbox read-only") && j.contains("--disable shell_tool") && j.contains("-m gpt-x"));
        assert!(j.contains("mcp_servers.coach.url=\"http://127.0.0.1:3000/mcp\"") && j.contains("bearer_token_env_var"));
        assert!(!j.contains("secret-token"), "token must not be on the command line");
        let m = parse_models(r#"{"models":[{"slug":"a","visibility":"list"},{"slug":"h","visibility":"hide"},{"slug":"b","visibility":"list"}]}"#);
        assert_eq!(m, vec!["a", "b"]);
        assert!(parse_models("nope").is_empty());
    }
}
