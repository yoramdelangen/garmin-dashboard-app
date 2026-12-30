//! Garmin Connect *Personal API* client (read-only, official).
//! Flow: POST api key -> 24h bearer token (plain text) -> GET on personal.connectapi.garmin.com.
pub mod extract;
pub mod fit;
pub mod sync;

use crate::config::Config;
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

const TOKEN_PATH: &str = "/personalapitoken-service/personal-api/personal-api-key/token";
const TOKEN_TTL: Duration = Duration::from_secs(23 * 3600);

pub struct Garmin {
    http: reqwest::Client,
    base: String,
    key: Option<String>,
    token: Mutex<Option<(String, Instant)>>,
}

impl Garmin {
    pub fn new(cfg: &Config) -> Self {
        Self {
            http: reqwest::Client::new(),
            base: cfg.garmin_base.trim_end_matches('/').to_string(),
            key: cfg.garmin_key.clone(),
            token: Mutex::new(None),
        }
    }

    pub fn configured(&self) -> bool {
        self.key.is_some()
    }

    /// Verify the key by exchanging it for a token.
    pub async fn test(&self) -> Result<()> {
        self.token(true).await.map(|_| ())
    }

    async fn token(&self, force: bool) -> Result<String> {
        let mut guard = self.token.lock().await;
        if !force {
            if let Some((t, at)) = guard.as_ref() {
                if at.elapsed() < TOKEN_TTL {
                    return Ok(t.clone());
                }
            }
        }
        let key = self.key.as_ref().context("GARMIN_PERSONAL_API_KEY not set")?;
        let resp = self
            .http
            .post(format!("{}{}", self.base, TOKEN_PATH))
            .header("Authorization", format!("ApiKey {key}"))
            .send()
            .await?;
        if !resp.status().is_success() {
            bail!("garmin token exchange failed: {}", resp.status());
        }
        let body = resp.text().await?;
        let body = body.trim();
        // The token comes back as plain text; tolerate a JSON wrapper just in case.
        let token = if body.starts_with('{') {
            let v: Value = serde_json::from_str(body)?;
            v.get("access_token").or_else(|| v.get("accessToken")).and_then(|x| x.as_str()).context("no token in json")?.to_string()
        } else {
            body.trim_matches('"').to_string()
        };
        *guard = Some((token.clone(), Instant::now()));
        Ok(token)
    }

    pub async fn get(&self, path: &str, query: &[(&str, String)]) -> Result<Value> {
        for attempt in 0..2 {
            let token = self.token(attempt == 1).await?;
            let resp = self
                .http
                .get(format!("{}{}", self.base, path))
                .bearer_auth(token)
                .query(query)
                .send()
                .await?;
            if resp.status() == reqwest::StatusCode::UNAUTHORIZED && attempt == 0 {
                continue; // refresh token once
            }
            if resp.status() == reqwest::StatusCode::NO_CONTENT {
                return Ok(Value::Null);
            }
            if !resp.status().is_success() {
                bail!("garmin GET {path} -> {}", resp.status());
            }
            return Ok(resp.json().await.unwrap_or(Value::Null));
        }
        bail!("garmin GET {path}: unauthorized")
    }

    /// Like `get`, but returns the raw body (used for the activity FIT download). Capped at 30 MB.
    pub async fn get_bytes(&self, path: &str) -> Result<Vec<u8>> {
        for attempt in 0..2 {
            let token = self.token(attempt == 1).await?;
            let resp = self.http.get(format!("{}{}", self.base, path)).bearer_auth(token).send().await?;
            if resp.status() == reqwest::StatusCode::UNAUTHORIZED && attempt == 0 {
                continue;
            }
            if !resp.status().is_success() {
                bail!("garmin GET {path} -> {}", resp.status());
            }
            if resp.content_length().unwrap_or(0) > 30 * 1024 * 1024 {
                bail!("garmin GET {path}: file too large");
            }
            return Ok(resp.bytes().await?.to_vec());
        }
        bail!("garmin GET {path}: unauthorized")
    }
}
