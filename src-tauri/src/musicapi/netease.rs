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

    /// Logged-in user id from `/login/status` -> `data.profile.userId`.
    /// `login_status` has no top-level `code`, so it must not go through `ensure_code`.
    pub async fn current_uid(&self) -> Option<u64> {
        self.login_status().await.ok().and_then(|v| {
            v.pointer("/data/profile/userId")
                .and_then(|u| u.as_u64())
                .or_else(|| v.pointer("/data/profile/userId").and_then(|u| u.as_str()).and_then(|s| s.parse().ok()))
        })
    }

    /// Ids of the user's liked songs. Without `uid` the service uses the
    /// logged-in cookie session (the reliable view); with `uid` it may be stale.
    pub async fn liked_ids(&self, uid: Option<u64>) -> Result<Vec<u64>, String> {
        let params = uid.map(|u| vec![("uid", u.to_string())]).unwrap_or_default();
        let v = self.get("/likelist", params).await?;
        let ids = v.get("ids").and_then(|a| a.as_array()).cloned().unwrap_or_default();
        Ok(ids.iter().filter_map(|x| x.as_u64()).collect())
    }

    /// Like / unlike a song. `like=true` adds the red heart, `false` removes it.
    /// Endpoint contract matches the reference `NeteaseCloudMusicApi` `like` module
    /// (`/api/radio/like`, POST weapi) exposed here as GET `/like?id=&like=`.
    pub async fn set_like(&self, id: u64, like: bool) -> Result<Value, String> {
        let v = self.get("/like", vec![
            ("id", id.to_string()),
            ("like", like.to_string()),
        ]).await?;
        Self::ensure_code(v)
    }

    /// Login health check used by `music_status`.
    /// Download raw bytes from an arbitrary URL (audio / cover / external).
    /// Netease CDN direct links are plain HTTP and need no cookie, but we send
    /// the configured cookie + a browser UA when present for robustness.
    pub async fn download_bytes(&self, url: &str) -> Result<Vec<u8>, String> {
        let mut req = self.http.get(url)
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .header("Referer", "https://music.163.com/");
        if !self.cfg.cookie.is_empty() {
            req = req.header("Cookie", &self.cfg.cookie);
        }
        // Longer timeout for audio files (a few MB).
        let resp = req.timeout(Duration::from_secs(120)).send().await
            .map_err(|e| format!("下载失败: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("下载 HTTP {}", resp.status()));
        }
        let bytes = resp.bytes().await.map_err(|e| format!("读取下载内容失败: {e}"))?;
        Ok(bytes.to_vec())
    }

    /// Resolve a playable direct URL for a song. Returns (url, file_type, size).
    /// If the song is VIP / unavailable, `url` is empty and `code` is embedded
    /// in the song_url response — handled by the flow layer.
    pub async fn song_audio(&self, id: &str, level: &str) -> Result<(String, String, u64), String> {
        let v = self.song_url(id, level).await?;
        let data = v.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default();
        let first = data.first().cloned().unwrap_or_else(|| json!({}));
        let url = first.get("url").and_then(|u| u.as_str()).unwrap_or("").to_string();
        let kind = first.get("type").and_then(|t| t.as_str()).unwrap_or("mp3").to_string();
        let size = first.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
        Ok((url, kind, size))
    }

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
