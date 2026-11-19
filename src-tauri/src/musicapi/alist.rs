//! AList / OpenList API client. Ports the endpoints used by the Flutter client
//! in `services/alist_api.dart`. Token is kept in memory after login.

use super::config::AlistCfg;
use serde_json::{json, Value};
use std::sync::RwLock;
use std::time::Duration;

#[derive(Clone)]
pub struct AlistClient {
    cfg: AlistCfg,
    http: reqwest::Client,
    token: std::sync::Arc<RwLock<String>>,
}

impl AlistClient {
    pub fn new(cfg: AlistCfg) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { cfg, http, token: std::sync::Arc::new(RwLock::new(String::new())) }
    }

    fn base(&self) -> String {
        self.cfg.base_url.trim_end_matches('/').to_string()
    }

    fn auth(&self) -> Option<String> {
        self.token.read().ok().and_then(|t| {
            if t.is_empty() { None } else { Some(t.clone()) }
        })
    }

    /// Login and cache the token. Returns the token.
    pub async fn login(&self) -> Result<String, String> {
        let url = format!("{}/api/auth/login", self.base());
        let resp = self.http.post(&url)
            .json(&json!({
                "username": self.cfg.username,
                "password": self.cfg.password,
            }))
            .send().await.map_err(|e| format!("登录请求失败: {e}"))?;
        let v: Value = resp.json().await.map_err(|e| format!("JSON 解析失败: {e}"))?;
        if v.get("code").and_then(|c| c.as_i64()) != Some(200) {
            return Err(v.get("message").and_then(|m| m.as_str()).unwrap_or("登录失败").to_string());
        }
        let token = v.pointer("/data/token").and_then(|t| t.as_str())
            .ok_or("登录响应缺少 token")?.to_string();
        if let Ok(mut t) = self.token.write() {
            *t = token.clone();
        }
        Ok(token)
    }

    /// Ensure we have a token, logging in on demand.
    async fn ensure_auth(&self) -> Result<String, String> {
        if let Some(t) = self.auth() { return Ok(t); }
        self.login().await
    }

    async fn post_auth(&self, path: &str, body: Value) -> Result<Value, String> {
        let token = self.ensure_auth().await?;
        let url = format!("{}{}", self.base(), path);
        let resp = self.http.post(&url)
            .header("Authorization", token)
            .json(&body)
            .send().await.map_err(|e| format!("请求失败: {e}"))?;
        let status = resp.status();
        let v: Value = resp.json().await.map_err(|e| format!("JSON 解析失败({status}): {e}"))?;
        if v.get("code").and_then(|c| c.as_i64()) != Some(200) {
            return Err(v.get("message").and_then(|m| m.as_str()).unwrap_or("请求失败").to_string());
        }
        Ok(v)
    }

    /// List a directory. Returns the raw `data.content` array.
    pub async fn list_directory(&self, path: &str) -> Result<Value, String> {
        let v = self.post_auth("/api/fs/list", json!({ "path": path })).await?;
        Ok(v.pointer("/data/content").cloned().unwrap_or(json!([])))
    }

    /// Get the (time-limited) raw playable URL for a file.
    pub async fn get_file_url(&self, path: &str) -> Result<String, String> {
        let v = self.post_auth("/api/fs/get", json!({ "path": path })).await?;
        v.pointer("/data/raw_url").and_then(|u| u.as_str()).map(|s| s.to_string())
            .ok_or("响应缺少 raw_url".into())
    }

    /// Search files.
    pub async fn search(&self, keywords: &str, path: &str) -> Result<Value, String> {
        let v = self.post_auth("/api/fs/search", json!({
            "parent": path,
            "keywords": keywords,
            "scope": 0,
            "page": 1,
            "per_page": 100,
        })).await?;
        Ok(v.pointer("/data/content").cloned().unwrap_or(json!([])))
    }

    pub async fn check(&self) -> Result<Value, String> {
        let mut result = json!({
            "base_url": self.base(),
            "username": self.cfg.username,
            "logged_in": false
        });
        match self.login().await {
            Ok(_) => { result["logged_in"] = json!(true); }
            Err(e) => { result["error"] = json!(e); }
        }
        Ok(result)
    }
}
