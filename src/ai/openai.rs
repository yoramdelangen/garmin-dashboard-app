use super::*;
use serde_json::json;

pub struct OpenAi {
    http: reqwest::Client,
    key: String,
    model: Option<String>,
    base: String,
}
impl OpenAi {
    pub fn new(key: String, model: Option<String>) -> Self {
        Self { http: reqwest::Client::new(), key, model, base: std::env::var("OPENAI_BASE_URL").unwrap_or_else(|_| "https://api.openai.com".into()) }
    }
}

#[async_trait]
impl Llm for OpenAi {
    async fn list_models(&self) -> Result<Vec<String>> {
        let resp = self.http.get(format!("{}/v1/models", self.base)).bearer_auth(&self.key).send().await?;
        let status = resp.status();
        let v: Value = resp.json().await?;
        if !status.is_success() {
            bail!("openai {status}: {}", v["error"]["message"].as_str().unwrap_or("request failed"));
        }
        let mut ids: Vec<String> = v["data"].as_array().cloned().unwrap_or_default().iter().filter_map(|m| m["id"].as_str().map(String::from)).collect();
        // Keep chat-capable families only; drop audio/image/embedding/moderation etc.
        ids.retain(|m| (m.starts_with("gpt-") || m.starts_with("o1") || m.starts_with("o3") || m.starts_with("o4") || m.starts_with("chatgpt"))
            && !["audio", "realtime", "transcribe", "tts", "image", "embedding", "moderation", "search", "instruct"].iter().any(|b| m.contains(b)));
        ids.sort_by(|a, b| b.cmp(a));
        Ok(ids)
    }

    async fn complete(&self, system: &str, msgs: &[Msg], tools: &[ToolDef]) -> Result<Reply> {
        let model = self.model.as_deref().ok_or_else(|| anyhow::anyhow!("no AI model selected yet (choose one on the Setup page)"))?;
        let mut messages = vec![json!({"role": "system", "content": system})];
        for m in msgs {
            match m {
                Msg::User(t) => messages.push(json!({"role": "user", "content": t})),
                Msg::UserImages { text, images } => {
                    let mut parts: Vec<Value> = vec![json!({"type": "text", "text": text})];
                    parts.extend(images.iter().map(|i| json!({"type": "image_url", "image_url": {"url": format!("data:{};base64,{}", i.mime, i.b64)}})));
                    messages.push(json!({"role": "user", "content": parts}));
                }
                Msg::Assistant { text, calls } => {
                    let mut o = json!({"role": "assistant", "content": if text.is_empty() { Value::Null } else { json!(text) }});
                    if !calls.is_empty() {
                        o["tool_calls"] = calls
                            .iter()
                            .map(|c| json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": c.args.to_string()}}))
                            .collect();
                    }
                    messages.push(o);
                }
                Msg::ToolResult { id, content } => {
                    messages.push(json!({"role": "tool", "tool_call_id": id, "content": content}))
                }
            }
        }
        let tool_defs: Vec<Value> = tools
            .iter()
            .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.schema}}))
            .collect();
        let mut body = json!({"model": model, "messages": messages});
        if !tool_defs.is_empty() {
            body["tools"] = json!(tool_defs);
        }
        let resp = self
            .http
            .post(format!("{}/v1/chat/completions", self.base))
            .bearer_auth(&self.key)
            .json(&body)
            .send()
            .await?;
        let status = resp.status();
        let v: Value = resp.json().await?;
        if !status.is_success() {
            bail!("openai {status}: {v}");
        }
        let m = &v["choices"][0]["message"];
        let calls = m["tool_calls"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|c| ToolCall {
                id: c["id"].as_str().unwrap_or_default().to_string(),
                name: c["function"]["name"].as_str().unwrap_or_default().to_string(),
                args: serde_json::from_str(c["function"]["arguments"].as_str().unwrap_or("{}")).unwrap_or(json!({})),
            })
            .collect();
        Ok(Reply { text: m["content"].as_str().unwrap_or("").to_string(), calls })
    }
}
