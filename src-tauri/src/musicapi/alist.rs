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

    /// Create a directory (and parents) via AList `/api/fs/mkdir`.
    /// Idempotent: AList returns code=200 even if the directory already exists.
    pub async fn mkdir(&self, path: &str) -> Result<Value, String> {
        self.post_auth("/api/fs/mkdir", json!({ "path": path })).await
    }

    /// List a directory. Returns the raw `data.content` array.
    pub async fn list_directory(&self, path: &str) -> Result<Value, String> {
        let v = self.post_auth("/api/fs/list", json!({ "path": path })).await?;
        Ok(v.pointer("/data/content").cloned().unwrap_or(json!([])))
    }

    /// Get the (time-limited) raw playable URL for a file.
    pub async fn get_file_url(&self, path: &str) -> Result<String, String> {
        let v = self.post_auth("/api/fs/get", json!({ "path": path })).await?;
        let raw = v.pointer("/data/raw_url").and_then(|u| u.as_str())
            .ok_or_else(|| "响应缺少 raw_url".to_string())?;
        if raw.starts_with('/') {
            Ok(format!("{}{}", self.base(), raw))
        } else {
            Ok(raw.to_string())
        }
    }

    /// Get file metadata via AList `/api/fs/get`. Returns `data` object.
    pub async fn get_file_info(&self, path: &str) -> Result<Value, String> {
        let v = self.post_auth("/api/fs/get", json!({ "path": path })).await?;
        v.pointer("/data").cloned().ok_or_else(|| "响应缺少 data 字段".to_string())
    }

    /// Fetch full file bytes via `/api/fs/get` raw_url.
    pub async fn fetch_file_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        let url = self.get_file_url(path).await?;
        let mut req = self.http.get(&url);
        if let Some(token) = self.auth() {
            req = req.header("Authorization", token);
        }
        let resp = req.send().await.map_err(|e| format!("下载文件失败: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("下载文件返回状态码: {}", resp.status()));
        }
        let bytes = resp.bytes().await.map_err(|e| format!("读取文件内容失败: {e}"))?;
        Ok(bytes.to_vec())
    }

    /// Fetch byte range via `/api/fs/get` raw_url.
    pub async fn fetch_file_range(&self, path: &str, start: u64, end: u64) -> Result<Vec<u8>, String> {
        let url = self.get_file_url(path).await?;
        let mut req = self.http.get(&url).header("Range", format!("bytes={start}-{end}"));
        if let Some(token) = self.auth() {
            req = req.header("Authorization", token);
        }
        let resp = req.send().await.map_err(|e| format!("读取文件范围失败: {e}"))?;
        let bytes = resp.bytes().await.map_err(|e| format!("读取文件内容失败: {e}"))?;
        Ok(bytes.to_vec())
    }

    /// Upload a file to a directory:
    ///   PUT /api/fs/put  +  Authorization  +  File-Path (URL-encoded full path)
    ///   with the RAW file bytes as body (NOT multipart — see note below).
    ///
    /// `dir_path` is the target directory (e.g. `/nas/lyrics`), `filename` the
    /// file name. Returns the raw AList response (`code == 200` on success).
    pub async fn upload_file(&self, dir_path: &str, filename: &str, bytes: &[u8]) -> Result<Value, String> {
        let token = self.ensure_auth().await?;
        let full_path = format!("{}/{}", dir_path.trim_end_matches('/'), filename);
        let encoded = urlencoding::encode(&full_path).to_string();
        let url = format!("{}/api/fs/put", self.base());

        // AList / OpenList `/api/fs/put` reads the request body as RAW file
        // bytes; the target path comes from the `File-Path` header. Verified on
        // 192.168.1.128:5244 (2026-11-19): a multipart body is stored verbatim
        // (boundary + headers become part of the file), while raw bytes round-trip
        // byte-for-byte. Flutter's `MultipartRequest` here would corrupt files.
        let resp = self.http.put(&url)
            .header("Authorization", token)
            .header("File-Path", encoded)
            .header("Content-Type", "application/octet-stream")
            .body(bytes.to_vec())
            .send().await.map_err(|e| format!("上传请求失败: {e}"))?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| format!("读取响应失败({status}): {e}"))?;
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| format!("JSON 解析失败({status}): {e} → {}", text.chars().take(160).collect::<String>()))?;
        if v.get("code").and_then(|c| c.as_i64()) != Some(200) {
            return Err(v.get("message").and_then(|m| m.as_str()).unwrap_or("上传失败").to_string());
        }
        Ok(v)
    }

    /// Convenience: save UTF-8 text content as a file (e.g. lyrics / metadata).
    /// Mirrors Flutter `saveAndUploadFile()`.
    pub async fn save_text(
        &self,
        base_name: &str,
        content: &str,
        ext: &str,
        parent_path: &str,
    ) -> Result<Value, String> {
        let filename = format!("{}.{}", base_name, ext.trim_start_matches('.'));
        self.upload_file(parent_path, &filename, content.as_bytes()).await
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Live round-trip test against the configured AList instance.
    /// Ignored by default (needs the service running). Run with:
    ///   cargo test --lib alist::tests::upload_roundtrip -- --ignored --nocapture
    /// Writes a uniquely-named file, reads it back and compares bytes, then deletes it.
    #[tokio::test]
    #[ignore = "requires a live AList service; run explicitly"]
    async fn upload_roundtrip() {
        let cfg = super::super::config::MusicApiConfig::load().alist;
        let client = AlistClient::new(cfg);
        let dir = "/nas/grassmusic_probe";
        let name = format!("gm_rs_roundtrip_{}.txt", std::process::id());
        let content = format!("rust-upload-roundtrip 中文 {}", name);

        let up = client.upload_file(dir, &name, content.as_bytes()).await;
        assert!(up.is_ok(), "upload failed: {:?}", up.err());
        println!("upload response: {:?}", up.unwrap());

        // Read back via the raw URL and compare byte-for-byte.
        let path = format!("{}/{}", dir, name);
        let url = client.get_file_url(&path).await.expect("get_file_url failed");
        let back = reqwest::get(&url).await.expect("fetch raw failed").text().await.expect("body failed");
        assert_eq!(back, content, "uploaded bytes must round-trip exactly");
        println!("round-trip content MATCH: {}", back);

        // Cleanup.
        let token = client.ensure_auth().await.unwrap();
        let url = format!("{}/api/fs/remove", client.base());
        let _ = client.http.post(&url)
            .header("Authorization", token)
            .json(&json!({"dir": dir, "names": [name]}))
            .send().await;
    }
}
