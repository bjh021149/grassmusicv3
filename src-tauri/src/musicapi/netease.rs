//! Netease Cloud Music API client (binaryify / NeteaseCloudMusicApi).
//! Ports the endpoints used by the Flutter client in `services/netease_api.dart`.

use super::config::{csrf_from_cookie, NeteaseCfg};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone)]
pub struct NeteaseClient {
    cfg: NeteaseCfg,
    http: reqwest::Client,
}

impl NeteaseClient {
    pub fn new(cfg: NeteaseCfg) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { cfg, http }
    }

    fn base(&self) -> String {
        self.cfg.base_url.trim_end_matches('/').to_string()
    }

    /// GET with cookie + X-CSRF-Token, mirroring the Flutter `_createHeaders`.
    async fn get(&self, endpoint: &str, params: Vec<(&str, String)>) -> Result<Value, String> {
        let url = format!("{}{}", self.base(), endpoint);
        let mut req = self.http.get(&url).query(&params);
        if !self.cfg.cookie.is_empty() {
            req = req.header("Cookie", &self.cfg.cookie);
        }
        if let Some(csrf) = csrf_from_cookie(&self.cfg.cookie) {
            req = req.header("X-CSRF-Token", csrf);
        }
        let resp = req.send().await.map_err(|e| format!("请求失败: {e}"))?;
        let status = resp.status();
        let body = resp.text().await.map_err(|e| format!("读取响应失败: {e}"))?;
        if !status.is_success() {
            return Err(format!("HTTP {status}: {}", &body.chars().take(200).collect::<String>()));
        }
        serde_json::from_str::<Value>(&body).map_err(|e| format!("JSON 解析失败: {e}"))
    }

    fn ensure_code(v: Value) -> Result<Value, String> {
        let code = v.get("code").and_then(|c| c.as_i64()).unwrap_or(-1);
        if code == 200 {
            Ok(v)
        } else {
            let msg = v.get("msg").and_then(|m| m.as_str()).unwrap_or("未知错误");
            Err(format!("网易云返回 code={code}: {msg}"))
        }
    }

    /// Search songs / playlists. `type`: 1=song, 1000=playlist.
    pub async fn search(&self, keywords: &str, kind: i64, limit: i64, offset: i64) -> Result<Value, String> {
        let v = self.get("/search", vec![
            ("keywords", keywords.to_string()),
            ("type", kind.to_string()),
            ("limit", limit.to_string()),
            ("offset", offset.to_string()),
        ]).await?;
        Self::ensure_code(v)
    }

    pub async fn daily_songs(&self) -> Result<Value, String> {
        let v = self.get("/recommend/songs", vec![]).await?;
        Self::ensure_code(v)
    }

    /// Batch song detail by comma-joined ids.
    pub async fn song_detail(&self, ids: &str) -> Result<Value, String> {
        let v = self.get("/song/detail", vec![("ids", ids.to_string())]).await?;
        Self::ensure_code(v)
    }

    /// Playable URL. Adds `os=pc` cookie like Flutter `_createHeadersv1`.
    pub async fn song_url(&self, id: &str, level: &str) -> Result<Value, String> {
        let url = format!("{}/song/url/v1", self.base());
        let mut cookie = self.cfg.cookie.clone();
        if !cookie.is_empty() && !cookie.contains("os=") {
            cookie.push_str("; os=pc");
        }
        let mut req = self.http.get(&url).query(&[
            ("id", id),
            ("level", level),
        ]);
        if !cookie.is_empty() {
            req = req.header("Cookie", cookie);
        }
        if let Some(csrf) = csrf_from_cookie(&self.cfg.cookie) {
            req = req.header("X-CSRF-Token", csrf);
        }
        let resp = req.send().await.map_err(|e| format!("请求失败: {e}"))?;
        let body = resp.text().await.map_err(|e| format!("读取响应失败: {e}"))?;
        let v: Value = serde_json::from_str(&body).map_err(|e| format!("JSON 解析失败: {e}"))?;
        Self::ensure_code(v)
    }

    /// Raw lyric (single `lrc` string), as used by Flutter's older code path.
    pub async fn lyric(&self, id: &str) -> Result<Value, String> {
        let v = self.get("/lyric", vec![("id", id.to_string())]).await?;
        Self::ensure_code(v)
    }

    /// New multi-track lyric endpoint used by Flutter `getLyricNew()`
    /// (lrc / tlyric / klyric / yrc / romalrc). This is the one to parse.
    pub async fn lyric_new(&self, id: &str) -> Result<Value, String> {
        let v = self.get("/lyric/new", vec![("id", id.to_string())]).await?;
        Self::ensure_code(v)
    }

    pub async fn playlist_detail(&self, id: &str) -> Result<Value, String> {
        let v = self.get("/playlist/detail", vec![("id", id.to_string())]).await?;
        Self::ensure_code(v)
    }

    pub async fn user_playlists(&self, uid: &str) -> Result<Value, String> {
        let v = self.get("/user/playlist", vec![("uid", uid.to_string())]).await?;
        Self::ensure_code(v)
    }

    pub async fn login_status(&self) -> Result<Value, String> {
        self.get("/login/status", vec![]).await
    }

    /// Login health check used by `music_status`.
    pub async fn check(&self) -> Result<Value, String> {
        let mut result = json!({
            "base_url": self.base(),
            "cookie_present": !self.cfg.cookie.is_empty(),
            "reachable": false
        });
        match self.login_status().await {
            Ok(v) => {
                let logged = v.pointer("/data/profile")
                    .and_then(|p| p.get("userId"))
                    .is_some();
                result["reachable"] = json!(true);
                result["logged_in"] = json!(logged);
            }
            Err(e) => {
                result["error"] = json!(e);
            }
        }
        Ok(result)
    }
}
