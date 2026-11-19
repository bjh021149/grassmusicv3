//! OpenList metadata service (scraper-api) client.
//!
//! Endpoints implemented per `/help/music_meta` and `/help/music_version`:
//!   POST /music/meta      write song / singer / album metadata
//!   POST /music/version   write music file versions (AList absolute paths)
//!   GET  /search          search the media index
//!   GET  /meta/{media_id} metadata only
//!   GET  /versions/{media_id}  version paths only
//!   GET  /health          service health
//!
//! The service does NOT fetch from the network — the client gathers Netease
//! metadata and AList paths and writes them here.

use super::config::MetadataCfg;
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone)]
pub struct MetadataClient {
    base: String,
    http: reqwest::Client,
}

impl MetadataClient {
    pub fn new(cfg: MetadataCfg) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { base: cfg.base_url.trim_end_matches('/').to_string(), http }
    }

    async fn get(&self, path: &str, query: Vec<(&str, String)>) -> Result<Value, String> {
        let url = format!("{}{}", self.base, path);
        let resp = self.http.get(&url).query(&query).send().await
            .map_err(|e| format!("请求失败: {e}"))?;
        let status = resp.status();
        let body = resp.text().await.map_err(|e| format!("读取响应失败: {e}"))?;
        if !status.is_success() {
            return Err(format!("HTTP {status}: {}", &body.chars().take(300).collect::<String>()));
        }
        serde_json::from_str(&body).map_err(|e| format!("JSON 解析失败: {e}"))
    }

    async fn post(&self, path: &str, body: Value) -> Result<Value, String> {
        let url = format!("{}{}", self.base, path);
        let resp = self.http.post(&url).json(&body).send().await
            .map_err(|e| format!("请求失败: {e}"))?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| format!("读取响应失败: {e}"))?;
        let parsed: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));
        if !status.is_success() {
            return Err(format!("HTTP {status}: {}", &text.chars().take(300).collect::<String>()));
        }
        Ok(parsed)
    }

    pub async fn health(&self) -> Result<Value, String> {
        self.get("/health", vec![]).await
    }

    /// Search the index. `kind` can be song / singer / album / movie / tv.
    pub async fn search(&self, q: &str, kind: &str, limit: i64) -> Result<Value, String> {
        let mut query = vec![("q", q.to_string()), ("limit", limit.to_string())];
        if !kind.is_empty() { query.push(("type", kind.to_string())); }
        self.get("/search", query).await
    }

    pub async fn get_meta(&self, media_id: &str) -> Result<Value, String> {
        self.get(&format!("/meta/{}", media_id), vec![]).await
    }

    pub async fn get_versions(&self, media_id: &str) -> Result<Value, String> {
        self.get(&format!("/versions/{}", media_id), vec![]).await
    }

    /// Write metadata records. Each record needs `type`, `media_id`
    /// (64-lowercase-hex), `netease_id`, `name`.
    /// Pass a single object, an array, or `{"records":[...]}` — max 200.
    pub async fn write_meta(&self, records: Value) -> Result<Value, String> {
        self.post("/music/meta", records).await
    }

    /// Write file versions. Each needs `media_id` (64-hex) and `path`
    /// (AList absolute path starting with `/`). Max 500.
    pub async fn write_version(&self, versions: Value) -> Result<Value, String> {
        self.post("/music/version", versions).await
    }
}
