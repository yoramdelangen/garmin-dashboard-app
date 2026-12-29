use super::*;
use serde_json::json;

pub struct Anthropic {
    http: reqwest::Client,
    key: String,
    model: Option<String>,
    base: String,
}
impl Anthropic {
    pub fn new(key: String, model: Option<String>) -> Self {
        Self { http: reqwest::Client::new(), key, model, base: std::env::var("ANTHROPIC_BASE_URL").unwrap_or_else(|_| "https://api.anthropic.com".into()) }
    }
}

#[async_trait]
impl Llm for Anthropic {
    async fn list_models(&self) -> Result<Vec<String>> {
        let resp = self
            .http
            .get(format!("{}/v1/models?limit=100", self.base))
            .header("x-api-key", &self.key)
            .header("anthropic-version", "2023-06-01")
            .send()
            .await?;
        let status = resp.status();
        let v: Value = resp.json().await?;
        if !status.is_success() {
            bail!("anthropic {status}: {}", v["error"]["message"].as_str().unwrap_or("request failed"));
        }
        Ok(v["data"].as_array().cloned().unwrap_or_default().iter().filter_map(|m| m["id"].as_str().map(String::from)).collect())
    }

    async fn complete(&self, system: &str, msgs: &[Msg], tools: &[ToolDef]) -> Result<Reply> {
        let model = self.model.as_deref().ok_or_else(|| anyhow::anyhow!("no AI model selected yet (choose one on the Setup page)"))?;
        let mut messages: Vec<Value> = vec![];
        for m in msgs {
            match m {
                Msg::User(t) => messages.push(json!({"role": "user", "content": t})),
                Msg::UserImages { text, images } => {
                    let mut blocks: Vec<Value> = images.iter().map(|i| json!({"type": "image", "source": {"type": "base64", "media_type": i.mime, "data": i.b64}})).collect();
                    blocks.push(json!({"type": "text", "text": text}));
                    messages.push(json!({"role": "user", "content": blocks}));
                }
                Msg::Assistant { text, calls } => {
                    let mut blocks = vec![];
                    if !text.is_empty() {
                        blocks.push(json!({"type": "text", "text": text}));
                    }
                    for c in calls {
                        blocks.push(json!({"type": "tool_use", "id": c.id, "name": c.name, "input": c.args}));
                    }
                    messages.push(json!({"role": "assistant", "content": blocks}));
                }
                Msg::ToolResult { id, content } => {
                    let block = json!({"type": "tool_result", "tool_use_id": id, "content": content});
                    // Consecutive tool results must share ONE user message.
                    let merged = messages.last_mut().and_then(|l| {
                        let is_results = l["role"] == "user"
                            && l["content"].as_array().map(|a| a.first().map(|b| b["type"] == "tool_result").unwrap_or(false)).unwrap_or(false);
                        is_results.then(|| l["content"].as_array_mut()).flatten()
                    });
                    match merged {
                        Some(arr) => arr.push(block),
                        None => messages.push(json!({"role": "user", "content": [block]})),
                    }
                }
            }
        }
        let tool_defs: Vec<Value> = tools
            .iter()
            .map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.schema}))
            .collect();
        let mut body = json!({
            "model": model, "max_tokens": 2048, "system": system, "messages": messages,
        });
        if !tool_defs.is_empty() {
            body["tools"] = json!(tool_defs);
        }
        let resp = self
            .http
            .post(format!("{}/v1/messages", self.base))
            .header("x-api-key", &self.key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await?;
        let status = resp.status();
        let v: Value = resp.json().await?;
        if !status.is_success() {
            bail!("anthropic {status}: {v}");
        }
        let mut text = String::new();
        let mut calls = vec![];
        for b in v["content"].as_array().cloned().unwrap_or_default() {
            match b["type"].as_str() {
                Some("text") => text.push_str(b["text"].as_str().unwrap_or("")),
                Some("tool_use") => calls.push(ToolCall {
                    id: b["id"].as_str().unwrap_or_default().to_string(),
                    name: b["name"].as_str().unwrap_or_default().to_string(),
                    args: b["input"].clone(),
                }),
                _ => {}
            }
        }
        Ok(Reply { text, calls })
    }
}
