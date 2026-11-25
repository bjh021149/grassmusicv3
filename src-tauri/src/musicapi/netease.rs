//! Netease Cloud Music API client (binaryify / NeteaseCloudMusicApi).
//! Ports the endpoints used by the Flutter client in `services/netease_api.dart`.

use super::config::{csrf_from_cookie, NeteaseCfg};
use serde::Serialize;
use serde_json::{json, Value};
use std::time::Duration;

/// 已登录账号的展示资料，供本地档案在仍是默认值时套用。
#[derive(Debug, Clone, Serialize)]
pub struct NeteaseLoginProfile {
    pub user_id: u64,
    pub nickname: String,
    pub avatar_url: Option<String>,
    /// 用户面板背景图，来自 `/user/detail?uid=` 的 `profile.backgroundUrl`。
    pub background_url: Option<String>,
}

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

    /// 毫秒时间戳，专用于 `timestamp` 破缓存参数。
    fn now_ms() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    }

    /// 统一补 `timestamp`：**所有**读都要新鲜数据。
    ///
    /// 实测（2026-11-21）：这台服务的 `/likelist` 与 `/playlist/detail` 对不带
    /// `timestamp` 的 GET 会回 CDN 旧快照 —— 刚点的红心（写接口明明成功了）
    /// 要等缓存过期才看得见，表现为「点赞无效」「顺序不对」。加上它立刻最新，
    /// 代价只是一次源站查询。⚠️ 别在个别调用点上补，补在 helper 里才不会漏。
    fn stamp(params: &mut Vec<(&'static str, String)>) {
        if !params.iter().any(|(k, _)| *k == "timestamp") {
            params.push(("timestamp", Self::now_ms().to_string()));
        }
    }

    /// GET with cookie + X-CSRF-Token, mirroring the Flutter `_createHeaders`.
    async fn get(&self, endpoint: &str, mut params: Vec<(&'static str, String)>) -> Result<Value, String> {
        Self::stamp(&mut params);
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

    /// POST with the same headers as `get`. 写接口（`/like`）只认 POST：
    /// GET 会 405，或更糟 —— 被上层吞成 `code=200` 的假成功。
    async fn post(&self, endpoint: &str, mut params: Vec<(&'static str, String)>) -> Result<Value, String> {
        Self::stamp(&mut params);
        let url = format!("{}{}", self.base(), endpoint);
        let mut req = self.http.post(&url).query(&params);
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
        let code = v.get("code")
            .or_else(|| v.get("status"))
            .and_then(|c| c.as_i64())
            .unwrap_or(-1);
        if code == 200 {
            Ok(v)
        } else {
            let msg = v.get("msg")
                .or_else(|| v.get("message"))
                .and_then(|m| m.as_str())
                .unwrap_or("未知错误");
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

    /// Daily recommended playlists (`/recommend/resource`, 30 items, needs login).
    /// Each item carries `id`, `name`, `picUrl`, `playCount`, `trackCount` and
    /// `creator.nickname` — enough to build the home cover wall without any
    /// extra detail call.
    pub async fn recommend_resource(&self) -> Result<Value, String> {
        let v = self.get("/recommend/resource", vec![]).await?;
        Self::ensure_code(v)
    }

    /// Public recommendation pool (`/personalized/playlist`), no login needed.
    ///
    /// 这是把首页歌单墙填满的唯一可靠来源：`/recommend/resource` 是个性化裁剪
    /// 过的，某些账号只回 6 条。`limit` 实测被服务端如实兑现（30/60/100 都
    /// 返回对应条数，2026-11-20 探针），这里上限钳到 100 防呆。
    pub async fn personalized_playlist(&self, limit: i64) -> Result<Value, String> {
        let v = self.get(
            "/personalized/playlist",
            vec![("limit", limit.clamp(1, 100).to_string())],
        )
        .await?;
        Self::ensure_code(v)
    }

    /// Mark a daily-recommended song as "not interested"; the service returns a
    /// fresh replacement song in `data`.
    pub async fn recommend_dislike(&self, id: u64) -> Result<Value, String> {
        let v = self.get("/recommend/songs/dislike", vec![("id", id.to_string())]).await?;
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

    /// 已登录账号的昵称、头像与用户面板背景图。
    /// `/login/status` 没有顶层 `code`（只有 `data.code`），所以复用它而不走 `ensure_code`。
    /// 背景图走 `/user/detail?uid=`（实测 `/login/status` 的 profile 偶尔为 null，不可靠）。
    /// 详情请求失败只留空背景，不影响基础资料返回。未登录或资料不全返回 None。
    pub async fn login_profile(&self) -> Option<NeteaseLoginProfile> {
        let mut info = Self::parse_login_profile(&self.login_status().await.ok()?)?;
        if let Ok(v) = self.user_detail(&info.user_id.to_string()).await {
            info.background_url = Self::parse_background_url(&v);
        }
        Some(info)
    }

    /// 用户详情：`/user/detail?uid=`。返回结构带顶层 `code`，走 `ensure_code`。
    pub async fn user_detail(&self, uid: &str) -> Result<Value, String> {
        let v = self.get("/user/detail", vec![("uid", uid.to_string())]).await?;
        Self::ensure_code(v)
    }

    /// 纯解析：`/user/detail` 的背景图在 `profile.backgroundUrl`（实测 http 版，
    /// 前端会升 https）。空串/null 视为无背景。
    fn parse_background_url(v: &Value) -> Option<String> {
        v.pointer("/profile/backgroundUrl")
            .and_then(|u| u.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    /// 纯解析：实测 `/login/status` 顶层只有 `data`，资料在 `data.profile`。
    fn parse_login_profile(v: &Value) -> Option<NeteaseLoginProfile> {
        let p = v.pointer("/data/profile").filter(|p| !p.is_null())?;
        let user_id = p
            .get("userId")
            .and_then(|u| u.as_u64())
            .or_else(|| {
                p.get("userId")
                    .and_then(|u| u.as_str())
                .and_then(|s| s.parse().ok())
            })?;
        let nickname = p.get("nickname")?.as_str()?.trim();
        if nickname.is_empty() {
            return None;
        }
        let avatar_url = p
            .get("avatarUrl")
            .and_then(|a| a.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        Some(NeteaseLoginProfile {
            user_id,
            nickname: nickname.to_string(),
            avatar_url,
            background_url: None,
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

    /// Fetch full song objects for a batch of ids (chunks of 100, the
    /// `/song/detail` practical limit). Used to hydrate `/likelist` ids with
    /// the metadata the local "Liked tracks" table needs (title/artist/cover).
    pub async fn songs_by_ids(&self, ids: &[u64]) -> Result<Vec<Value>, String> {
        let mut out = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(100) {
            let joined = chunk.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            let v = self.song_detail(&joined).await?;
            if let Some(arr) = v.get("songs").and_then(|x| x.as_array()) {
                out.extend(arr.iter().cloned());
            }
        }
        Ok(out)
    }

    /// The "我喜欢的音乐" playlist, **in the order the official client shows it**.
    ///
    /// 顺序必须取歌单的 `trackIds`（specialType=5，按收藏时间倒序），
    /// ⛔ 不是 `/likelist` 的 `ids` 数组 —— 两个数组内容相同、顺序不同：
    /// 实测 2026-11-20 `/likelist` 给 `[866018207, 167942, 106500, …]`，
    /// 而客户端界面是 `[866018207, 30706498, 297951, …]`。用 likelist 顺序排序，
    /// 本地列表就永远跟客户端对不上（这也是「Liked tracks 顺序不对」的根因）。
    pub async fn liked_songs(&self) -> Result<Vec<Value>, String> {
        let ids = self.liked_order_ids().await?;
        self.songs_by_ids(&ids).await
    }

    /// Ids of liked songs in display order (newest-like first).
    /// Falls back to `/likelist` order — the set stays right, only the order
    /// may differ — when the playlist lookup fails for any reason.
    pub async fn liked_order_ids(&self) -> Result<Vec<u64>, String> {
        if let Some(pid) = self.liked_playlist_id().await {
            match self.playlist_detail(&pid.to_string()).await {
                Ok(v) => {
                    let ids: Vec<u64> = v
                        .pointer("/playlist/trackIds")
                        .and_then(|a| a.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|t| t.get("id").and_then(|x| x.as_u64()))
                                .collect()
                        })
                        .unwrap_or_default();
                    if !ids.is_empty() {
                        return Ok(ids);
                    }
                    log::warn!("[netease] 喜欢歌单 trackIds 为空，回退 /likelist 顺序");
                }
                Err(e) => log::warn!("[netease] 喜欢歌单详情失败，回退 /likelist 顺序 : {e}"),
            }
        } else {
            log::warn!("[netease] 未找到 specialType=5 的歌单，回退 /likelist 顺序");
        }
        self.liked_ids(None).await
    }

    /// id of "我喜欢的音乐" in the user's own playlist list (specialType = 5).
    async fn liked_playlist_id(&self) -> Option<u64> {
        let uid = self.current_uid().await?;
        let v = self.user_playlists(&uid.to_string()).await.ok()?;
        v.get("playlist")
            .and_then(|a| a.as_array())?
            .iter()
            .find(|p| p.get("specialType").and_then(|s| s.as_u64()) == Some(5))
            .and_then(|p| p.get("id"))
            .and_then(|i| i.as_u64())
    }

    /// Like / unlike a song. `like=true` adds the red heart, `false` removes it.
    /// Endpoint contract matches the reference `NeteaseCloudMusicApi` `like` module
    /// (`/api/radio/like`, POST weapi) exposed here as GET `/like?id=&like=`.
    /// 红心 / 取消红心（`/like`，POST）。
    ///
    /// 写是有效的：实测点了以后账号 likelist 5 秒内 +1。之前以为「假成功」，
    /// 实际是**读**侧缓存 —— 见 `stamp`。返回值里的 `songs` 常为空数组，
    /// 那是服务端没填，不代表失败，判据要看之后的 likelist。
    pub async fn set_like(&self, id: u64, like: bool) -> Result<Value, String> {
        let v = self.post("/like", vec![
            ("id", id.to_string()),
            ("like", like.to_string()),
        ]).await?;
        Self::ensure_code(v)
    }

    /// 收藏或取消收藏歌单（`/playlist/subscribe`）。
    /// `t`: 1 为收藏，2 为取消收藏。
    /// `id`: 歌单 id。
    pub async fn playlist_subscribe(&self, id: u64, t: i32) -> Result<Value, String> {
        let params = vec![
            ("id", id.to_string()),
            ("t", t.to_string()),
        ];
        let v = match self.post("/playlist/subscribe", params.clone()).await {
            Ok(v) => v,
            Err(e) if e.contains("405") || e.contains("404") => {
                self.get("/playlist/subscribe", params).await?
            }
            Err(e) => return Err(e),
        };
        Self::ensure_code(v)
    }

    /// 对歌单添加或删除歌曲（`/playlist/tracks`）。
    /// `op`: "add" 为增加，"del" 为删除。
    /// `pid`: 歌单 id。
    /// `tracks`: 歌曲 id，可多个，逗号隔开。
    pub async fn playlist_tracks(&self, op: &str, pid: u64, tracks: &str) -> Result<Value, String> {
        let params = vec![
            ("op", op.to_string()),
            ("pid", pid.to_string()),
            ("tracks", tracks.to_string()),
        ];
        let v = match self.post("/playlist/tracks", params.clone()).await {
            Ok(v) => v,
            Err(e) if e.contains("405") || e.contains("404") => {
                self.get("/playlist/tracks", params).await?
            }
            Err(e) => return Err(e),
        };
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

    /// Quality levels tried in order when resolving a playable URL.
    /// NOTE (measured 2026-11-21): on this Netease API build `excellent`/`high`
    /// return `url: null` (code -110) for every song while `hires`/`lossless`
    /// return real flac links. So the caller's preferred level is tried first,
    /// then every other level — the first non-empty url wins. This keeps sync
    /// and playback on one code path and survives a broken default level.
    pub const LEVELS: [&'static str; 5] = ["hires", "lossless", "excellent", "higher", "standard"];

    /// Build the level trial order: caller's preference first, then the shared
    /// ladder, with duplicates removed. Pure so it can be unit-tested.
    fn audio_level_order(level: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::with_capacity(6);
        if !level.is_empty() { out.push(level.to_string()); }
        for l in Self::LEVELS {
            if !out.iter().any(|x| x == l) { out.push(l.to_string()); }
        }
        out
    }

    /// Resolve a playable direct URL for a song. Returns (url, file_type, size).
    /// Tries the requested `level` first, then every level in `LEVELS`, and
    /// returns the first response carrying a non-empty `url`. Returns an empty
    /// url only when ALL levels yield none (genuinely unavailable / VIP).
    pub async fn song_audio(&self, id: &str, level: &str) -> Result<(String, String, u64), String> {
        let mut last_err = String::new();
        // Preferred level first, then the shared fallback ladder (dedup).
        for lvl in Self::audio_level_order(level) {
            let v = match self.song_url(id, &lvl).await {
                Ok(v) => v,
                Err(e) => { last_err = e; continue; }
            };
            let data = v.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default();
            let first = data.first().cloned().unwrap_or_else(|| json!({}));
            let url = first.get("url").and_then(|u| u.as_str()).unwrap_or("");
            if !url.is_empty() {
                let kind = first.get("type").and_then(|t| t.as_str()).unwrap_or("mp3").to_string();
                let size = first.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
                return Ok((url.to_string(), kind, size));
            }
            if let Some(msg) = first.get("msg").and_then(|m| m.as_str()).filter(|m| !m.is_empty()) {
                last_err = msg.to_string();
            }
        }
        // All levels empty: surface the last real reason (or a clear hint) so
        // the flow layer records a structured, meaningful asset failure.
        Err(if last_err.is_empty() {
            "所有音质档位均无可用播放直链（可能需要会员 / 版权限制）".to_string()
        } else {
            format!("所有音质档位均无可用播放直链: {last_err}")
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 回退阶梯：首选档位在前，其余档位补齐，且不重复。
    #[test]
    fn audio_level_order_prefers_caller_then_dedup() {
        // 首选 excellent（实测空直链）→ 它仍排第一，但后面必须有 hires 兜底。
        let order = NeteaseClient::audio_level_order("excellent");
        assert_eq!(order.first().unwrap(), "excellent");
        assert!(order.contains(&"hires".to_string()));
        assert!(order.contains(&"lossless".to_string()));
        assert!(order.contains(&"standard".to_string()));
        // 首选已在阶梯中 ⇒ 不重复。
        let count = order.iter().filter(|l| *l == "excellent").count();
        assert_eq!(count, 1, "首选档位不应重复出现");
        assert_eq!(order.len(), NeteaseClient::LEVELS.len());

        // 自定义/未知档位也被保留，随后补齐阶梯。
        let order2 = NeteaseClient::audio_level_order("custom");
        assert_eq!(order2.first().unwrap(), "custom");
        assert_eq!(order2.len(), NeteaseClient::LEVELS.len() + 1);

        // 空档位 ⇒ 仅阶梯本身。
        assert_eq!(NeteaseClient::audio_level_order("").len(), NeteaseClient::LEVELS.len());
    }

    /// 取自实测响应：`/login/status` 顶层只有 `data`，资料在 `data.profile`。
    #[test]
    fn parses_login_profile_from_data_profile() {
        let v = json!({
            "data": { "code": 200, "profile": {
                "userId": 10934775,
                "nickname": "  blinker  ",
                "avatarUrl": " http://p1.music.126.net/x/y.jpg "
            }}
        });
        let p = NeteaseClient::parse_login_profile(&v).unwrap();
        assert_eq!(p.user_id, 10934775);
        assert_eq!(p.nickname, "blinker");
        assert_eq!(p.avatar_url.as_deref(), Some("http://p1.music.126.net/x/y.jpg"));
    }

    /// 取自实测 `/user/detail`：背景在 profile.backgroundUrl，无 backgroundCoverUrl。
    #[test]
    fn parses_background_url_from_user_detail() {
        let v = json!({
            "code": 200,
            "profile": {
                "userId": 10934775,
                "backgroundUrl": " http://p1.music.126.net/x/y.jpg ",
                "backgroundCoverUrl": null
            }
        });
        assert_eq!(
            NeteaseClient::parse_background_url(&v).as_deref(),
            Some("http://p1.music.126.net/x/y.jpg")
        );
        // 缺字段 / null / 空串 ⇒ 无背景。
        assert_eq!(NeteaseClient::parse_background_url(&json!({"code": 200})), None);
        assert_eq!(
            NeteaseClient::parse_background_url(&json!({"profile": {"backgroundUrl": null}})),
            None
        );
        assert_eq!(
            NeteaseClient::parse_background_url(&json!({"profile": {"backgroundUrl": "  "}})),
            None
        );
    }

    #[test]
    fn login_profile_missing_or_partial_returns_none_or_no_avatar() {
        // 未登录：profile 为 null。
        assert!(NeteaseClient::parse_login_profile(&json!({"data": {"profile": null}})).is_none());
        // 空昵称视为无效。
        assert!(NeteaseClient::parse_login_profile(&json!({
            "data": {"profile": {"userId": 1, "nickname": "  "}}
        })).is_none());
        // 有昵称但没头像仍可用（更新逻辑会跳过头像）。
        let p = NeteaseClient::parse_login_profile(&json!({
            "data": {"profile": {"userId": "42", "nickname": "n"}}
        })).unwrap();
        assert_eq!(p.user_id, 42);
        assert_eq!(p.avatar_url, None);
    }
}
