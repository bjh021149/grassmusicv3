//! Tauri commands exposing the three music backends to the frontend.
//! All clients are built from runtime config; state is stored per client in
//! memory where relevant (e.g. AList token).

use super::config::{self, MusicApiConfig};
use super::{alist, lyric, metadata, netease};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use tauri::{Emitter, State};

use crate::entity::library::library_cache::LibraryCacheCreate;
use crate::entity::playlist::playlist_source::PlaylistSourceUpsert;
use crate::repository::library::library_cache_repository::LibraryCacheRepository;
use crate::repository::playlist::playlist_source_repository::{
    song_from_extra, write_tracks, PlaylistSourceRepository, PlaylistSourceTrackInput,
};
use crate::repository::playlist::track_liked_repository::{
    TrackLikedRepository, ORIGIN_LOCAL, ORIGIN_REMOTE,
};
use crate::state::AppState;

/// Shared clients. Held behind an Arc so a settings change can swap the whole
/// bundle in one write — an in-flight request keeps its old Arc and finishes
/// safely, while every later command sees the new credentials.
struct Clients {
    netease: netease::NeteaseClient,
    alist: alist::AlistClient,
    metadata: metadata::MetadataClient,
}

fn build_clients() -> Arc<Clients> {
    let cfg = MusicApiConfig::load();
    Arc::new(Clients {
        netease: netease::NeteaseClient::new(cfg.netease),
        alist: alist::AlistClient::new(cfg.alist),
        metadata: metadata::MetadataClient::new(cfg.metadata),
    })
}

static CLIENTS: std::sync::OnceLock<RwLock<Arc<Clients>>> = std::sync::OnceLock::new();

fn clients_slot() -> &'static RwLock<Arc<Clients>> {
    CLIENTS.get_or_init(|| RwLock::new(build_clients()))
}

fn clients() -> Arc<Clients> {
    clients_slot()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// Client partagé avec la chaîne de lecture : un morceau `netease://` demande
/// son URL CDN au moment où le lecteur l'ouvre (et pas seulement à la recherche).
pub fn netease_client() -> netease::NeteaseClient {
    clients().netease.clone()
}

/// Client partagé OpenList / AList pour la bibliothèque et la lecture
pub fn alist_client() -> alist::AlistClient {
    clients().alist.clone()
}

/// Generate a 64-char lowercase hex id (two UUID v4 joined, no dashes).
/// Required by /music/meta and /music/version.
pub fn new_media_id() -> String {
    let a = uuid::Uuid::new_v4().simple().to_string();
    let b = uuid::Uuid::new_v4().simple().to_string();
    format!("{a}{b}")
}

#[tauri::command]
pub fn music_new_media_id() -> String {
    new_media_id()
}

/// Status of all three backends (used by the settings/health page).
#[tauri::command]
pub async fn music_status() -> Value {
    let c = clients();
    let (ne, al, md) = tokio::join!(
        c.netease.check(),
        c.alist.check(),
        c.metadata.health(),
    );
    json!({
        "netease": ne.ok(),
        "alist": al.ok(),
        "metadata": md.ok(),
    })
}

/// Current music-backend config for the settings screen. Secrets are masked.
#[tauri::command]
pub fn musicapi_get_config() -> Value {
    config::public_view(&MusicApiConfig::load())
}

/// Merge a settings-screen patch into the raw config JSON.
///
/// `null` / missing secrets mean "keep the stored value"; `""` clears one.
/// Kept as a pure function so the merge rules can be unit-tested without
/// touching the real config file.
fn apply_config_patch(raw: &mut Value, patch: &Value) -> Result<(), String> {
    let is_url = |v: &str| {
        let v = v.trim();
        (v.starts_with("http://") || v.starts_with("https://"))
            && v.len() > v.find("//").unwrap_or(0) + 2
    };
    let text = |group: &str, key: &str| -> Option<String> {
        patch.get(group).and_then(|g| g.get(key)).and_then(|v| v.as_str()).map(str::to_string)
    };

    let mut changes = Vec::new();
    for group in ["netease", "alist", "metadata"] {
        if let Some(base) = text(group, "base_url") {
            if !is_url(&base) {
                return Err(format!("{group}.base_url must be an http(s) URL"));
            }
            changes.push((group.to_string(), "base_url".to_string(), base));
        }
    }
    if let Some(v) = text("alist", "username") {
        changes.push(("alist".into(), "username".into(), v));
    }
    for (group, key) in [("netease", "cookie"), ("alist", "password")] {
        if let Some(v) = text(group, key) {
            changes.push((group.to_string(), key.to_string(), v));
        }
    }
    if let Some(root) = patch.get("music_root_path").and_then(|v| v.as_str()) {
        if root.trim().is_empty() {
            return Err("music_root_path cannot be empty".into());
        }
        changes.push(("_".into(), "music_root_path".into(), config::normalize_root(root)));
    }

    for (group, key, value) in changes {
        if group == "_" {
            raw["music_root_path"] = json!(value);
        } else {
            if !raw.get(&group).is_some_and(|v| v.is_object()) {
                raw[&group] = json!({});
            }
            raw[&group][&key] = json!(value);
        }
    }
    Ok(())
}

/// Persist settings and rebuild every client so the next request uses the new
/// endpoints/credentials without restarting the app.
#[tauri::command]
pub fn musicapi_update_config(payload: Value) -> Result<Value, String> {
    let mut raw = config::load_raw_value();
    apply_config_patch(&mut raw, &payload)?;
    config::write_raw_value(&raw)?;

    *clients_slot()
        .write()
        .unwrap_or_else(|e| e.into_inner()) = build_clients();

    // Stale CDN URLs and lyric payloads belong to the old configuration.
    crate::service::external_server::track_service::clear_netease_urls();
    crate::commands::tags::lyrics_command::clear_netease_lyrics();

    Ok(config::public_view(&MusicApiConfig::load()))
}

// ── Netease ────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn netease_search(keywords: String, kind: i64, limit: i64, offset: i64) -> Result<Value, String> {
    clients().netease.search(&keywords, kind, limit, offset).await
}

#[tauri::command]
pub async fn netease_daily_songs() -> Result<Value, String> {
    clients().netease.daily_songs().await
}

/// Daily recommended playlists — powers the home cover wall.
#[tauri::command]
pub async fn netease_recommend_resource() -> Result<Value, String> {
    clients().netease.recommend_resource().await
}

/// Public recommendation pool — fills the home cover wall when
/// `/recommend/resource` returns too few items. No login required.
#[tauri::command]
pub async fn netease_personalized_playlist(limit: i64) -> Result<Value, String> {
    clients().netease.personalized_playlist(limit).await
}

/// "Not interested" on a daily song; the reply contains the replacement song.
#[tauri::command]
pub async fn netease_recommend_dislike(id: u64) -> Result<Value, String> {
    clients().netease.recommend_dislike(id).await
}

#[tauri::command]
pub async fn netease_song_detail(ids: String) -> Result<Value, String> {
    clients().netease.song_detail(&ids).await
}

#[tauri::command]
pub async fn netease_song_url(id: String, level: String) -> Result<Value, String> {
    let level = if level.is_empty() { "excellent".to_string() } else { level };
    clients().netease.song_url(&id, &level).await
}

#[tauri::command]
pub async fn netease_lyric(id: String) -> Result<Value, String> {
    clients().netease.lyric(&id).await
}

/// Fetch `/lyric/new` and parse all tracks into frontend-ready structured data.
/// `duration_ms` closes the last line's end time; pass 0 to leave it at the
/// last line's own start. Ports the Flutter parsing chain exactly.
#[tauri::command]
pub async fn netease_lyric_parsed(id: String, duration_ms: u64) -> Result<Value, String> {
    let raw = clients().netease.lyric_new(&id).await?;
    Ok(lyric::parse_lyric_response_json(&raw, duration_ms))
}

#[tauri::command]
pub async fn netease_playlist_detail(id: String) -> Result<Value, String> {
    clients().netease.playlist_detail(&id).await
}

#[tauri::command]
pub async fn netease_user_playlists(uid: String) -> Result<Value, String> {
    clients().netease.user_playlists(&uid).await
}

/// Current logged-in Netease uid (null when not logged in).
#[tauri::command]
pub async fn netease_current_uid() -> Result<Option<u64>, String> {
    Ok(clients().netease.current_uid().await)
}

/// Logged-in Netease display name and avatar (null when not logged in).
#[tauri::command]
pub async fn netease_login_profile() -> Result<Option<netease::NeteaseLoginProfile>, String> {
    Ok(clients().netease.login_profile().await)
}

/// Ids of liked songs. `uid=None` uses the logged-in cookie session.
#[tauri::command]
pub async fn netease_liked_ids(uid: Option<u64>) -> Result<Vec<u64>, String> {
    clients().netease.liked_ids(uid).await
}

/// Like / unlike a song.
#[tauri::command]
pub async fn netease_set_like(id: u64, like: bool) -> Result<Value, String> {
    clients().netease.set_like(id, like).await
}

// ── Netease likelist -> local "Liked tracks" ──────────────────────────────
// The special playlist "我喜欢的音乐" (specialType=5) *is* the likelist. We
// mirror it into track_liked as `netease://<id>/<name>` paths so the existing
// Liked-tracks page shows/plays/removes them like any other liked song.

/// `netease://<id>/<encoded title>` — same shape as the frontend `songPath()`,
/// so a song liked here and one played from the playlist wall share one path.
fn liked_song_path(id: u64, name: &str) -> String {
    let encoded: String = name
        .bytes()
        .map(|b| match b {
            // encodeURIComponent leaves A-Z a-z 0-9 - _ . ! ~ * ' ( ) intact.
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("netease://{id}/{encoded}")
}

/// Extract a song's display fields from `/song/detail` JSON.
fn liked_song_meta(song: &Value) -> Option<(u64, String, String, String, Option<String>, f64)> {
    let id = song.get("id")?.as_u64()?;
    let name = song.get("name")?.as_str()?.to_string();
    let artist = song
        .get("ar")
        .and_then(|a| a.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.get("name").and_then(|n| n.as_str())).collect::<Vec<_>>().join(" / "))
        .unwrap_or_default();
    let album = song.get("al").and_then(|a| a.get("name")).and_then(|n| n.as_str()).unwrap_or("").to_string();
    let cover = song
        .get("al")
        .and_then(|a| a.get("picUrl"))
        .and_then(|p| p.as_str())
        .map(|s| s.to_string());
    let duration = song.get("dt").and_then(|d| d.as_f64()).unwrap_or(0.0) / 1000.0;
    Some((id, name, artist, album, cover, duration))
}

/// Upsert one Netease song into `library_cache` + the catalog (`metadata` /
/// `version`), and return `(path, library_cache_id)`.
///
/// 收藏一首歌就把它完整落库：`library_cache` 供 Liked tracks 列表显示，
/// 三表（歌/专辑/歌手 + version.uri）供新目录消费。三表写失败只记日志 ——
/// 收藏本身是用户动作，不该因为目录补写失败而失败。
async fn cache_netease_song(
    pool: &sqlx::SqlitePool,
    song: &Value,
) -> Result<(String, i64), String> {
    let (id, name, artist, album, cover, duration) =
        liked_song_meta(song).ok_or_else(|| "song/detail entry missing id/name".to_string())?;
    let path = liked_song_path(id, &name);
    let cache: LibraryCacheCreate = LibraryCacheCreate {
        path: path.clone(),
        title: Some(name),
        artist: Some(artist),
        album: Some(album),
        album_artist: None,
        year: None,
        genre: None,
        track_number: None,
        disc_number: None,
        duration: Some(duration),
        bitrate: None,
        bits_per_sample: None,
        sample_rate: None,
        channels: None,
        audio_format: None,
        mime_type: None,
        file_size: None,
        extra_tags: None,
        thumbnail_path: cover,
    };
    let saved = LibraryCacheRepository::upsert_library_cache(pool, cache)
        .await
        .map_err(|e| format!("library_cache: {e}"))?;

    let facts = crate::service::media::catalog_service::facts_from_netease_song(song, Some(path.clone()));
    if let Err(e) = crate::service::media::catalog_service::upsert_song(pool, &facts).await {
        log::warn!("[liked] catalog upsert failed for {path}: {e}");
    }
    Ok((path, saved.id))
}

/// Upsert one Netease song into `library_cache` + `track_liked`.
/// `origin`: `ORIGIN_LOCAL`（本机点心）或 `ORIGIN_REMOTE`（likelist 同步）。
async fn mirror_liked_song(
    pool: &sqlx::SqlitePool,
    profil_id: i64,
    song: &Value,
    rank: Option<i64>,
    origin: &str,
) -> Result<String, String> {
    let (path, cache_id) = cache_netease_song(pool, song).await?;
    TrackLikedRepository::insert_if_absent(pool, &path, profil_id, Some(cache_id), origin)
        .await
        .map_err(|e| format!("track_liked: {e}"))?;
    // 云端顺序：「我喜欢的音乐」trackIds 的次序（最新红心在前）。
    // 必须显式写：整表同步时 created_at 全在同一秒，排序靠它是指望不上的。
    // 顺带把来源标成 remote —— 只有它才允许在下次对账时被删。
    if let Some(rank) = rank {
        TrackLikedRepository::set_rank(pool, &path, profil_id, rank)
            .await
            .map_err(|e| format!("track_liked rank: {e}"))?;
    }
    // 把收藏的歌曲加入到音乐库 (library_files + library_tracks)
    let _ = crate::service::library::library_service::ensure_track_in_library(pool, &path, Some(profil_id)).await;
    Ok(path)
}

/// 从 `netease://<id>/<title>` 取歌曲 id。
pub(crate) fn netease_id_from_path(path: &str) -> Option<u64> {
    path.strip_prefix("netease://")?.split('/').next()?.parse().ok()
}

/// 墓碑用的前缀：只到 id 段，标题编码变了也认得。
fn netease_like_prefix(id: u64) -> String {
    format!("netease://{id}/")
}

/// 某路径是否被本机取消过（`hidden` 是 `netease://<id>/` 前缀集合）。
fn is_hidden(hidden: &std::collections::HashSet<String>, path: &str) -> bool {
    hidden.iter().any(|prefix| path.starts_with(prefix.as_str()))
}

/// 对账：把账号 likelist 落到本地，删掉「服务端确认过但账号里已经没了」的行。
///
/// 两条不能破的约束：
/// 1. `origin='local'` 的行（本机点的心、云端还没确认过）**永不删** ——
///    离线或写失败时账号里没有它，删了就等于每次重启丢一次收藏。
///    下次同步在 likelist 里看到它时 `set_rank` 会升成 remote，此后才归对账管。
/// 2. 墓碑里的歌（本机取消过）即便账号 likelist 里还有也**不加回来**。
///
/// 返回 `(保留条数, 删除条数)`。
pub(crate) async fn reconcile_liked(
    pool: &sqlx::SqlitePool,
    profil_id: i64,
    songs: &[Value],
) -> Result<(usize, u64), String> {
    let hidden = TrackLikedRepository::hidden_like_prefixes(pool, profil_id)
        .await
        .map_err(|e| e.to_string())?;

    let mut keep = std::collections::HashSet::new();
    for (i, song) in songs.iter().enumerate() {
        let Some((id, name, ..)) = liked_song_meta(song) else { continue };
        if is_hidden(&hidden, &liked_song_path(id, &name)) {
            continue;
        }
        keep.insert(
            mirror_liked_song(pool, profil_id, song, Some(i as i64), ORIGIN_REMOTE).await?,
        );
    }
    let removed = TrackLikedRepository::remove_stale_remote(pool, profil_id, &keep)
        .await
        .map_err(|e| e.to_string())?;
    Ok((keep.len(), removed))
}

/// 确保一首网易歌在本地有完整元数据（`library_cache` + 三表）。
/// 已经缓存过就直接复用，否则按 path 里的 id 问 `/song/detail`。
/// 网络失败返回 `None`：补元数据不该阻塞收藏/播放本身。
pub(crate) async fn hydrate_netease_path(pool: &sqlx::SqlitePool, path: &str) -> Option<i64> {
    let id = netease_id_from_path(path)?;

    // 已经有封面就别再打网络：收藏、播放、历史刷新都会走到这里，
    // 每首都问一次 /song/detail 会拖慢列表且无意义（注释与实现此前不符）。
    if let Ok(Some(cache)) = LibraryCacheRepository::find_by_path(pool, path).await {
        if cache.thumbnail_path.as_deref().is_some_and(|s| !s.is_empty()) {
            return Some(cache.id);
        }
    }

    let v = clients().netease.song_detail(&id.to_string()).await.ok()?;
    let song = v.get("songs")?.as_array()?.first()?.clone();
    cache_netease_song(pool, &song).await.ok().map(|(_, cache_id)| cache_id)
}

/// 本机取消收藏一首网易歌：删行 + 记墓碑 + 尽力通知账号（网络失败只记日志）。
pub(crate) async fn forget_netease_like(pool: &sqlx::SqlitePool, profil_id: i64, path: &str) {
    let Some(id) = netease_id_from_path(path) else { return };
    let _ = TrackLikedRepository::hide_like(pool, &netease_like_prefix(id), profil_id).await;
    let _ = clients().netease.set_like(id, false).await;
}

/// 本机重新收藏一首网易歌：清掉墓碑。
pub(crate) async fn remember_netease_like(pool: &sqlx::SqlitePool, profil_id: i64, path: &str) {
    let Some(id) = netease_id_from_path(path) else { return };
    let _ = TrackLikedRepository::unhide_like(pool, &netease_like_prefix(id), profil_id).await;
}

/// Full sync: fetch the whole likelist and reconcile local `netease://` likes.
///
/// 只删「服务端确认过（origin=remote）且账号里已经没了」的行，本机点的心与
/// 有墓碑的歌都不动 —— 取消红心的写可能失败/被缓存挡住，账号里的残留不该把它顶回来。
/// 服务不可用/未登录则整体报错，本地表一行不动。
#[tauri::command]
pub async fn netease_sync_liked_tracks(
    state: State<'_, AppState>,
    profil_id: i64,
) -> Result<Value, String> {
    let songs = clients().netease.liked_songs().await?;
    let (total, removed) = reconcile_liked(&state.pool, profil_id, &songs).await?;
    Ok(json!({ "total": total, "removed": removed }))
}

/// Single-song local mirror for the ♥ button. `like=false` removes the row by
/// id (title may differ in encoding) and leaves a tombstone so the next sync
/// doesn't bring it back; `like=true` hydrates via `/song/detail`.
#[tauri::command]
pub async fn netease_like_track_local(
    state: State<'_, AppState>,
    profil_id: i64,
    id: u64,
    like: bool,
) -> Result<Value, String> {
    if like {
        let v = clients().netease.song_detail(&id.to_string()).await?;
        let song = v
            .get("songs")
            .and_then(|a| a.as_array())
            .and_then(|a| a.first())
            .ok_or_else(|| "song/detail returned no song".to_string())?;
        // 展示字段随返回值一起给：前端要把它**直接插进 Liked tracks**，
        // 不该再为一行新收藏去重读整张表。
        let (_, name, artist, album, cover, duration) =
            liked_song_meta(song).ok_or_else(|| "song/detail entry missing id/name".to_string())?;
        let path = mirror_liked_song(
            &state.pool,
            profil_id,
            song,
            None,
            ORIGIN_LOCAL,
        )
        .await?;
        remember_netease_like(&state.pool, profil_id, &path).await;
        Ok(json!({
            "path": path.clone(),
            "liked": true,
            "track": {
                "path": path,
                "title": name,
                "artist": artist,
                "album": album,
                "duration": duration,
                "thumbnail_path": cover,
            }
        }))
    } else {
        // path is netease://<id>/<anything> — match on the id segment exactly.
        let pattern = format!("netease://{id}/%");
        // 先把会被删掉的 path 读出来：前端要拿它把那一行**就地**从 Liked tracks
        // 摘掉，不该为了一个删除再重读整张表。
        let paths: Vec<String> = sqlx::query_scalar(
            "SELECT path FROM track_liked WHERE profil_id = ? AND path LIKE ?",
        )
        .bind(profil_id)
        .bind(&pattern)
        .fetch_all(&state.pool)
        .await
        .map_err(|e| e.to_string())?;
        let n = sqlx::query("DELETE FROM track_liked WHERE profil_id = ? AND path LIKE ?")
            .bind(profil_id)
            .bind(&pattern)
            .execute(&state.pool)
            .await
            .map_err(|e| e.to_string())?
            .rows_affected();
        // 账号 likelist 里它还在 ⇒ 不记墓碑的话下次对账会长回来。
        forget_netease_like(&state.pool, profil_id, &format!("netease://{id}/")).await;
        Ok(json!({ "removed": n, "paths": paths, "liked": false }))
    }
}

// ── Unified playlist directory (local + cloud) ─────────────────────────────
// Cloud playlist *metadata* is synced into `playlist_sources` so it can be
// pinned, cover-overridden and listed alongside local playlists. Tracks are
// NOT fetched here: `netease_playlist_tracks` lazy-loads them on open.

const PLAYLIST_KIND_NETEASE: &str = "netease";

/// Sync the user's Netease playlists into the unified directory (metadata only).
/// Returns the full directory so the UI can render from local state afterwards.
#[tauri::command]
pub async fn netease_sync_playlists(
    state: State<'_, AppState>,
    uid: String,
) -> Result<Value, String> {
    let v = clients().netease.user_playlists(&uid).await?;
    let arr = v.get("playlist").and_then(|p| p.as_array()).ok_or_else(|| "user/playlist: no playlist array".to_string())?;

    let mut count = 0i64;
    for p in arr {
        let remote_id = match p.get("id").and_then(|x| x.as_u64()) {
            Some(id) => id.to_string(),
            None => continue,
        };
        let name = p.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if name.is_empty() {
            continue;
        }
        let track_count = p.get("trackCount").and_then(|x| x.as_u64()).unwrap_or(0) as i64;
        let data = PlaylistSourceUpsert {
            kind: PLAYLIST_KIND_NETEASE.to_string(),
            remote_id: Some(remote_id),
            name,
            description: p.get("description").and_then(|x| x.as_str()).map(|s| s.to_string()),
            cover_url: p.get("coverImgUrl").and_then(|x| x.as_str()).map(|s| s.to_string()),
            track_count,
            extra: Some(p.to_string()),
        };
        PlaylistSourceRepository::upsert_remote(&state.pool, &data)
            .await
            .map_err(|e| format!("playlist_sources: {e}"))?;
        count += 1;
    }

    let all = PlaylistSourceRepository::list(&state.pool, None)
        .await
        .map_err(|e| format!("playlist_sources list: {e}"))?;
    Ok(json!({ "synced": count, "sources": all }))
}

/// 收藏或取消收藏网易云歌单（`/playlist/subscribe`）。
/// `t`: 1 为收藏，2 为取消收藏。
/// `id`: 歌单 id。
#[tauri::command]
pub async fn netease_playlist_subscribe(
    state: State<'_, AppState>,
    id: u64,
    t: i32,
) -> Result<Value, String> {
    let res = clients().netease.playlist_subscribe(id, t).await?;

    let rid = id.to_string();
    if t == 2 {
        // 取消收藏：从本地统一目录移除
        let _ = PlaylistSourceRepository::delete_by_remote(&state.pool, PLAYLIST_KIND_NETEASE, &rid).await;
    } else if t == 1 {
        // 收藏：从云端拉取歌单元数据并登记进本地统一目录
        if let Ok(detail_val) = clients().netease.playlist_detail(&rid).await {
            if let Some(p) = detail_val.get("playlist") {
                let name = p.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
                if !name.is_empty() {
                    let track_count = p.get("trackCount").and_then(|x| x.as_u64()).unwrap_or(0) as i64;
                    let data = PlaylistSourceUpsert {
                        kind: PLAYLIST_KIND_NETEASE.to_string(),
                        remote_id: Some(rid),
                        name,
                        description: p.get("description").and_then(|x| x.as_str()).map(|s| s.to_string()),
                        cover_url: p.get("coverImgUrl").and_then(|x| x.as_str()).map(|s| s.to_string()),
                        track_count,
                        extra: Some(p.to_string()),
                    };
                    let _ = PlaylistSourceRepository::upsert_remote(&state.pool, &data).await;
                }
            }
        }
    }

    Ok(res)
}

/// 对网易云歌单添加或删除歌曲（`/playlist/tracks`）。
/// `op`: "add" 为增加单曲，"del" 为删除。
/// `pid`: 歌单 id。
/// `tracks`: 歌曲 id，可多个，用逗号隔开。
#[tauri::command]
pub async fn netease_playlist_manipulate_tracks(
    state: State<'_, AppState>,
    op: String,
    pid: u64,
    tracks: String,
) -> Result<Value, String> {
    let res = clients().netease.playlist_tracks(&op, pid, &tracks).await?;

    // 操作成功后，清空本地对该歌单已缓存的 tracks，使下一次读取自动重新拉取最新列表
    let rid = pid.to_string();
    if let Ok(Some(source)) = PlaylistSourceRepository::find_by_remote(&state.pool, PLAYLIST_KIND_NETEASE, &rid).await {
        let _ = PlaylistSourceRepository::clear_tracks(&state.pool, source.id).await;
        // 如果能够拉到最新歌单详情，顺带更新 trackCount 与 extra
        if let Ok(detail_val) = clients().netease.playlist_detail(&rid).await {
            if let Some(p) = detail_val.get("playlist") {
                let track_count = p.get("trackCount").and_then(|x| x.as_u64()).unwrap_or(0) as i64;
                let _ = sqlx::query(
                    "UPDATE playlist_sources SET track_count = ?, extra = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
                )
                .bind(track_count)
                .bind(p.to_string())
                .bind(source.id)
                .execute(&state.pool)
                .await;
            }
        }
    }

    Ok(res)
}

/// List the unified playlist directory. `kind` filters by source when given.
#[tauri::command]
pub async fn playlist_sources_list(
    state: State<'_, AppState>,
    kind: Option<String>,
) -> Result<Value, String> {
    let all = PlaylistSourceRepository::list(&state.pool, kind.as_deref())
        .await
        .map_err(|e| format!("playlist_sources list: {e}"))?;
    Ok(json!({ "sources": all }))
}

/// Resolve one directory row by its remote id (cloud playlist detail page).
#[tauri::command]
pub async fn playlist_source_by_remote(
    state: State<'_, AppState>,
    kind: String,
    remote_id: String,
) -> Result<Value, String> {
    let found = PlaylistSourceRepository::find_by_remote(&state.pool, &kind, &remote_id)
        .await
        .map_err(|e| format!("playlist_source by remote: {e}"))?;
    Ok(json!({ "source": found }))
}

/// Register every local playlist into the unified directory (`kind='local'`),
/// so local and cloud playlists share one catalog. Idempotent.
#[tauri::command]
pub async fn playlist_sources_sync_local(
    state: State<'_, AppState>,
    profil_id: i64,
) -> Result<Value, String> {
    let locals = crate::repository::playlist::playlist_repository::PlaylistRepository::find_all_by_profile_id(
        &state.pool, profil_id, None,
    )
    .await
    .map_err(|e| format!("playlists: {e}"))?;

    let mut count = 0i64;
    for p in &locals {
        PlaylistSourceRepository::register_local(
            &state.pool,
            p.id,
            &p.name,
            p.description.as_deref(),
            p.cover.as_deref(),
            p.track_count,
        )
        .await
        .map_err(|e| format!("playlist_sources local: {e}"))?;
        count += 1;
    }
    Ok(json!({ "registered": count }))
}

/// Pin / unpin a unified playlist in the sidebar.
#[tauri::command]
pub async fn playlist_source_pin(
    state: State<'_, AppState>,
    id: i64,
    pinned: bool,
) -> Result<Value, String> {
    PlaylistSourceRepository::set_pin(&state.pool, id, pinned)
        .await
        .map_err(|e| format!("playlist_source pin: {e}"))?;
    Ok(json!({ "id": id, "pinned": pinned }))
}

/// Override a playlist cover (local path/URL). `null` clears it back to remote cover.
#[tauri::command]
pub async fn playlist_source_set_cover(
    state: State<'_, AppState>,
    id: i64,
    cover: Option<String>,
) -> Result<Value, String> {
    PlaylistSourceRepository::set_cover_override(&state.pool, id, cover.as_deref())
        .await
        .map_err(|e| format!("playlist_source cover: {e}"))?;
    Ok(json!({ "id": id, "cover": cover }))
}

/// Lazy-load a cloud playlist's tracks into `playlist_source_tracks` on first
/// open, then serve from local storage on subsequent opens. `force=true`
/// refetches. Accepts either `source_id` (already-registered row) or
/// `remote_id` (direct link): the latter registers the playlist first.
/// Returns the song objects (with cover) so playback reuses them.
#[tauri::command]
pub async fn netease_playlist_tracks(
    state: State<'_, AppState>,
    source_id: Option<i64>,
    remote_id: Option<String>,
    force: Option<bool>,
) -> Result<Value, String> {
    // 定位 source：优先 id，其次 remote id，都没有就报错。
    let mut source = if let Some(sid) = source_id {
        sqlx::query_as::<_, crate::entity::playlist::playlist_source::PlaylistSource>(
            "SELECT * FROM playlist_sources WHERE id = ?",
        )
        .bind(sid)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| e.to_string())?
    } else {
        None
    };
    if source.is_none() {
        if let Some(rid) = remote_id.as_deref() {
            source = PlaylistSourceRepository::find_by_remote(&state.pool, PLAYLIST_KIND_NETEASE, rid)
                .await
                .map_err(|e| e.to_string())?;
        }
    }

    // 已缓存且不强制刷新：直接读本地曲目。
    if let Some(s) = &source {
        if !force.unwrap_or(false)
            && PlaylistSourceRepository::tracks_synced(&state.pool, s.id)
                .await
                .map_err(|e| e.to_string())?
        {
            let rows = PlaylistSourceRepository::list_tracks(&state.pool, s.id)
                .await
                .map_err(|e| e.to_string())?;
            let songs: Vec<Value> = rows.iter().filter_map(|r| song_from_extra(r.extra.as_deref())).collect();
            return Ok(json!({ "source_id": s.id, "cached": true, "source": s, "songs": songs }));
        }
    }

    // 需要拉取：remote id 未知时从已登记的 source 取。
    let rid = match remote_id.clone().or_else(|| source.as_ref().and_then(|s| s.remote_id.clone())) {
        Some(r) => r,
        None => return Err("playlist source has no remote id".to_string()),
    };
    let v = clients().netease.playlist_detail(&rid).await?;
    let pl = v.get("playlist").ok_or_else(|| "playlist/detail: no playlist".to_string())?;
    let tracks = pl.get("tracks").and_then(|t| t.as_array()).ok_or_else(|| "playlist/detail: no tracks".to_string())?;

    // 未登记（直接链接）时，先按详情补登记元数据。
    let sid = match source.as_ref() {
        Some(s) => s.id,
        None => {
            let data = PlaylistSourceUpsert {
                kind: PLAYLIST_KIND_NETEASE.to_string(),
                remote_id: Some(rid.clone()),
                name: pl.get("name").and_then(|x| x.as_str()).unwrap_or(&rid).to_string(),
                description: pl.get("description").and_then(|x| x.as_str()).map(|s| s.to_string()),
                cover_url: pl.get("coverImgUrl").and_then(|x| x.as_str()).map(|s| s.to_string()),
                track_count: pl.get("trackCount").and_then(|x| x.as_u64()).unwrap_or(tracks.len() as u64) as i64,
                extra: Some(pl.to_string()),
            };
            PlaylistSourceRepository::upsert_remote(&state.pool, &data)
                .await
                .map_err(|e| format!("playlist_sources: {e}"))?
                .id
        }
    };

    let mut input = Vec::with_capacity(tracks.len());
    for (i, song) in tracks.iter().enumerate() {
        let (id, name, artist, album, cover, duration) = match liked_song_meta(song) {
            Some(m) => m,
            None => continue,
        };
        input.push(PlaylistSourceTrackInput {
            path: liked_song_path(id, &name),
            sort_index: i as i64,
            title: Some(name),
            artist: Some(artist),
            album: Some(album),
            cover_url: cover,
            duration: Some(duration),
            extra: Some(song.to_string()),
        });
    }
    let total = input.len() as i64;
    write_tracks(&state.pool, sid, &input).await.map_err(|e| format!("playlist_source tracks: {e}"))?;

    // 统一媒体模型：歌单本身登记成 playlist 行（名字 / 简介 / 封面 / 有序曲目 id）。
    // 曲目 id 由名称直接算出来，**不**在这里逐首写 song 行 ——
    // 一个千首歌单意味着几千次写入，打开页面会明显卡顿；
    // 单曲的 metadata + version 在真正播放时由 `catalog_service::ensure_for_path` 懒补。
    let track_media_ids: Vec<String> = tracks
        .iter()
        .map(|song| {
            let facts = crate::service::media::catalog_service::facts_from_netease_song(song, None);
            crate::core::media_id::song_id(&facts.name, &facts.album_name, &facts.singer_name)
        })
        .filter(|id| !id.is_empty())
        .collect();
    if let Some(pl_name) = pl.get("name").and_then(|x| x.as_str()) {
        if let Ok(row) = crate::service::media::catalog_service::upsert_playlist(
            &state.pool,
            pl_name,
            pl.get("description").and_then(|x| x.as_str()).map(|s| s.to_string()),
            pl.get("coverImgUrl").and_then(|x| x.as_str()).map(|s| s.to_string()),
            &track_media_ids,
        )
        .await
        {
            // 打开歌单即算一次浏览。
            let _ = crate::service::media::catalog_service::record_view(&state.pool, &row.media_id, 1).await;
        }
    }

    let source_row = sqlx::query_as::<_, crate::entity::playlist::playlist_source::PlaylistSource>(
        "SELECT * FROM playlist_sources WHERE id = ?",
    )
    .bind(sid)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| e.to_string())?;

    let songs: Vec<Value> = input.iter().filter_map(|t| song_from_extra(t.extra.as_deref())).collect();
    Ok(json!({ "source_id": sid, "cached": false, "total": total, "source": source_row, "songs": songs }))
}

// ── AList / OpenList ───────────────────────────────────────────────────────

#[tauri::command]
pub async fn alist_login() -> Result<Value, String> {
    let token = clients().alist.login().await?;
    Ok(json!({ "token": token }))
}

#[tauri::command]
pub async fn alist_list_directory(path: String) -> Result<Value, String> {
    clients().alist.list_directory(&path).await
}

#[tauri::command]
pub async fn alist_get_file_url(path: String) -> Result<String, String> {
    clients().alist.get_file_url(&path).await
}

#[tauri::command]
pub async fn alist_get_file_info(path: String) -> Result<Value, String> {
    clients().alist.get_file_info(&path).await
}

#[tauri::command]
pub async fn alist_search(keywords: String, path: String) -> Result<Value, String> {
    clients().alist.search(&keywords, &path).await
}

/// Upload raw bytes to a directory. `bytes` arrives as a JS array of numbers
/// (or base64 handled by the frontend wrapper).
#[tauri::command]
pub async fn alist_upload(dir_path: String, filename: String, bytes: Vec<u8>) -> Result<Value, String> {
    clients().alist.upload_file(&dir_path, &filename, &bytes).await
}

/// Save UTF-8 text as a file (lyrics, metadata, etc.) to AList.
#[tauri::command]
pub async fn alist_save_text(
    base_name: String,
    content: String,
    ext: String,
    parent_path: String,
) -> Result<Value, String> {
    clients().alist.save_text(&base_name, &content, &ext, &parent_path).await
}

// ── Metadata service ───────────────────────────────────────────────────────

#[tauri::command]
pub async fn meta_search(q: String, kind: String, limit: i64) -> Result<Value, String> {
    clients().metadata.search(&q, &kind, limit).await
}

#[tauri::command]
pub async fn meta_get(media_id: String) -> Result<Value, String> {
    clients().metadata.get_meta(&media_id).await
}

#[tauri::command]
pub async fn meta_versions(media_id: String) -> Result<Value, String> {
    clients().metadata.get_versions(&media_id).await
}

#[tauri::command]
pub async fn meta_write(records: Value) -> Result<Value, String> {
    clients().metadata.write_meta(records).await
}

#[tauri::command]
pub async fn version_write(versions: Value) -> Result<Value, String> {
    clients().metadata.write_version(versions).await
}

/// Convenience: write a single Netease song's metadata, generating media_id if
/// absent. Mirrors the Flutter "抓完 netease 后调用" flow.
#[tauri::command]
pub async fn netease_song_to_meta(
    state: State<'_, AppState>,
    song: Value,
    media_id: Option<String>,
) -> Result<Value, String> {
    // 本地 catalog 与云端 meta 用同一套 id 规则；调用方不传时按歌名/专辑/歌手算。
    let facts = crate::service::media::catalog_service::facts_from_netease_song(&song, None);
    let mid = media_id
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| crate::core::media_id::song_id(&facts.name, &facts.album_name, &facts.singer_name));

    let mut record = song.clone();
    record["type"] = json!("song");
    record["media_id"] = json!(mid);

    // 本地先落库（失败不影响云端写入），云端随后写。
    crate::service::media::catalog_service::upsert_song(&state.pool, &facts)
        .await
        .map_err(|e| format!("local catalog: {e}"))?;
    clients().metadata.write_meta(record).await
}

/// Build an independent flow client bundle (uses the same runtime config).
fn flow_clients() -> super::flow::FlowClients {
    super::flow::FlowClients::from_config(MusicApiConfig::load())
}

/// local -> cloud: sync one Netease song (download -> alist -> meta/version).
/// `level`: netease quality (standard|excellent|higher|lossless|hires).
/// `upload_assets`: false = meta-only (version.path = netease song id).
#[tauri::command]
pub async fn flow_sync_song(
    netease_id: String,
    level: String,
    upload_assets: bool,
) -> Result<Value, String> {
    let level = if level.trim().is_empty() { "standard".to_string() } else { level };
    let r = flow_clients().sync_song(&netease_id, &level, upload_assets).await;
    serde_json::to_value(r).map_err(|e| e.to_string())
}

/// Batch version of `flow_sync_song`; reports each song independently.
#[tauri::command]
pub async fn flow_sync_songs(
    netease_ids: Vec<String>,
    level: String,
    upload_assets: bool,
) -> Result<Value, String> {
    let level = if level.trim().is_empty() { "standard".to_string() } else { level };
    let flow = flow_clients();
    let mut results = Vec::new();
    for id in &netease_ids {
        results.push(flow.sync_song(id, &level, upload_assets).await);
    }
    let total = results.len();
    let ok = results.iter().filter(|r| r.ok).count();
    Ok(json!({ "total": total, "ok": ok, "failed": total - ok, "results": results }))
}

// ═══════════════════════════════════════════════════════════════════════════
// Liked tracks -> Library & OpenList sequential sync with anti-risk control
// ═══════════════════════════════════════════════════════════════════════════

static LIKED_OPENLIST_SYNC_RUNNING: AtomicBool = AtomicBool::new(false);
static LIKED_OPENLIST_SYNC_CANCEL: AtomicBool = AtomicBool::new(false);
static LIKED_OPENLIST_SYNC_STATUS: RwLock<Option<LikedOpenlistSyncProgress>> = RwLock::new(None);

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct LikedOpenlistSyncProgress {
    pub running: bool,
    pub total: usize,
    pub current_index: usize,
    pub current_title: String,
    pub current_artist: String,
    pub success_count: usize,
    pub skipped_count: usize,
    pub error_count: usize,
    pub status: String, // "syncing" | "waiting_delay" | "waiting_backoff" | "completed" | "cancelled" | "error" | "cancelling"
    pub message: Option<String>,
}

fn emit_liked_openlist_sync_progress(app: &tauri::AppHandle, progress: &LikedOpenlistSyncProgress) {
    if let Ok(mut guard) = LIKED_OPENLIST_SYNC_STATUS.write() {
        *guard = Some(progress.clone());
    }
    let _ = app.emit("liked_openlist_sync_progress", progress);
}

fn is_risk_control_error(err: &str) -> bool {
    let s = err.to_lowercase();
    s.contains("460") ||
    s.contains("429") ||
    s.contains("cheating") ||
    s.contains("anticheating") ||
    s.contains("频繁") ||
    s.contains("风控") ||
    s.contains("captcha") ||
    s.contains("验证码") ||
    s.contains("too many requests") ||
    s.contains("rate limit")
}

/// 同步用户所有红心歌曲到音乐库 (library_files + library_tracks)
#[tauri::command]
pub async fn sync_liked_tracks_to_library(
    state: State<'_, AppState>,
    profil_id: i64,
) -> Result<usize, String> {
    let paths: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT path FROM track_liked WHERE profil_id = ? ORDER BY sort_rank ASC, id DESC"
    )
    .bind(profil_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| format!("Query track_liked: {e}"))?;

    let total = paths.len();
    let mut synced = 0;
    for path in &paths {
        if crate::service::library::library_service::ensure_track_in_library(&state.pool, path, Some(profil_id)).await.is_ok() {
            synced += 1;
        }
    }
    log::info!("[liked_to_library] Synced {}/{} liked tracks to library for profile {}", synced, total, profil_id);
    Ok(synced)
}

#[tauri::command]
pub async fn get_liked_openlist_sync_status() -> Result<Option<LikedOpenlistSyncProgress>, String> {
    let guard = LIKED_OPENLIST_SYNC_STATUS.read().map_err(|e| e.to_string())?;
    Ok(guard.clone())
}

#[tauri::command]
pub async fn cancel_liked_openlist_sync() -> Result<(), String> {
    LIKED_OPENLIST_SYNC_CANCEL.store(true, Ordering::SeqCst);
    if let Ok(mut guard) = LIKED_OPENLIST_SYNC_STATUS.write() {
        if let Some(ref mut st) = *guard {
            st.status = "cancelling".to_string();
            st.message = Some("正在取消同步...".to_string());
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn sync_liked_tracks_to_openlist(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    profil_id: i64,
    level: Option<String>,
) -> Result<(), String> {
    if LIKED_OPENLIST_SYNC_RUNNING.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return Err("同步任务已在运行中".to_string());
    }
    LIKED_OPENLIST_SYNC_CANCEL.store(false, Ordering::SeqCst);

    let pool = state.pool.clone();
    let quality_level = level.unwrap_or_else(|| "standard".to_string());

    tauri::async_runtime::spawn(async move {
        run_liked_openlist_sync_task(app, pool, profil_id, quality_level).await;
        LIKED_OPENLIST_SYNC_RUNNING.store(false, Ordering::SeqCst);
    });

    Ok(())
}

async fn run_liked_openlist_sync_task(
    app: tauri::AppHandle,
    pool: sqlx::SqlitePool,
    profil_id: i64,
    quality_level: String,
) {
    let rows: Vec<(String, Option<i64>)> = match sqlx::query_as::<_, (String, Option<i64>)>(
        "SELECT path, library_cache_id FROM track_liked WHERE profil_id = ? ORDER BY sort_rank ASC, id DESC"
    )
    .bind(profil_id)
    .fetch_all(&pool)
    .await {
        Ok(r) => r,
        Err(e) => {
            log::error!("[liked_openlist_sync] Error fetching track_liked: {e}");
            return;
        }
    };

    struct Candidate {
        netease_id: u64,
        _path: String,
        title: String,
        artist: String,
    }

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut skipped_count = 0;

    for (path, cache_id) in &rows {
        if !path.starts_with("netease://") {
            skipped_count += 1;
            continue;
        }
        let Some(nid) = netease_id_from_path(path) else {
            skipped_count += 1;
            continue;
        };

        // Check if version table already has kind = 'openlist' or openlist:// for this song
        let mid_opt: Option<String> = sqlx::query_scalar("SELECT media_id FROM version WHERE uri = ? LIMIT 1")
            .bind(path)
            .fetch_optional(&pool)
            .await
            .unwrap_or(None);

        let mut already_synced = false;
        if let Some(ref mid) = mid_opt {
            let has_openlist: bool = sqlx::query_scalar::<_, i64>(
                "SELECT 1 FROM version WHERE media_id = ? AND (kind = 'openlist' OR uri LIKE 'openlist://%') LIMIT 1"
            )
            .bind(mid)
            .fetch_optional(&pool)
            .await
            .unwrap_or(None)
            .is_some();
            if has_openlist {
                already_synced = true;
            }
        }

        if already_synced {
            skipped_count += 1;
            continue;
        }

        let mut title = String::new();
        let mut artist = String::new();
        if let Ok(Some(cache)) = LibraryCacheRepository::find_by_path(&pool, path).await {
            if let Some(t) = cache.title { title = t; }
            if let Some(a) = cache.artist { artist = a; }
        } else if let Some(cid) = cache_id {
            if let Ok(Some(cache)) = sqlx::query_as::<_, crate::entity::library::library_cache::LibraryCache>(
                "SELECT * FROM library_cache WHERE id = ?"
            ).bind(cid).fetch_optional(&pool).await {
                if let Some(t) = cache.title { title = t; }
                if let Some(a) = cache.artist { artist = a; }
            }
        }

        if title.is_empty() {
            if let Some((_id, name)) = path.strip_prefix("netease://").and_then(|s| s.split_once('/')) {
                title = urlencoding::decode(name).unwrap_or(std::borrow::Cow::Borrowed(name)).into_owned();
            } else {
                title = format!("Song {nid}");
            }
        }
        if artist.is_empty() {
            artist = "NetEase".to_string();
        }

        candidates.push(Candidate {
            netease_id: nid,
            _path: path.clone(),
            title,
            artist,
        });
    }

    let total = candidates.len();
    let mut success_count = 0;
    let mut error_count = 0;

    let mut progress = LikedOpenlistSyncProgress {
        running: true,
        total,
        current_index: 0,
        current_title: String::new(),
        current_artist: String::new(),
        success_count,
        skipped_count,
        error_count,
        status: if total == 0 { "completed".to_string() } else { "syncing".to_string() },
        message: if total == 0 { Some("所有红心歌曲均已同步至 OpenList".to_string()) } else { None },
    };
    emit_liked_openlist_sync_progress(&app, &progress);

    if total == 0 {
        return;
    }

    for (idx, candidate) in candidates.iter().enumerate() {
        if LIKED_OPENLIST_SYNC_CANCEL.load(Ordering::SeqCst) {
            progress.running = false;
            progress.status = "cancelled".to_string();
            progress.message = Some("用户取消了同步".to_string());
            emit_liked_openlist_sync_progress(&app, &progress);
            return;
        }

        progress.current_index = idx + 1;
        progress.current_title = candidate.title.clone();
        progress.current_artist = candidate.artist.clone();
        progress.status = "syncing".to_string();
        progress.message = None;
        emit_liked_openlist_sync_progress(&app, &progress);

        let nid_str = candidate.netease_id.to_string();
        let sync_res = flow_clients().sync_song(&nid_str, &quality_level, true).await;

        if sync_res.ok {
            if let Some(audio_asset) = sync_res.assets.iter().find(|a| a.kind == "song" && a.ok) {
                let openlist_uri = crate::core::remote::alist_to_openlist_uri(&audio_asset.path);
                let ext = std::path::Path::new(&audio_asset.path)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("flac")
                    .to_uppercase();

                let facts = crate::service::media::catalog_service::SongFacts {
                    name: sync_res.song_name.clone(),
                    album_name: sync_res.album.clone(),
                    singer_name: sync_res.singer.clone(),
                    year: None,
                    duration_ms: None,
                    cover_url: None,
                    extra: None,
                    uri: Some(openlist_uri.clone()),
                    kind: Some("openlist".to_string()),
                    format: Some(ext.clone()),
                    bitrate: None,
                    sample_rate: None,
                    size: Some(audio_asset.bytes as i64),
                    source: Some("openlist".to_string()),
                    version_label: Some(ext.clone()),
                };
                let _ = crate::service::media::catalog_service::upsert_song(&pool, &facts).await;

                // Ensure in library_files / library_tracks (favorite is set because its sister NetEase track is in track_liked)
                let _ = crate::service::library::library_service::ensure_track_in_library(&pool, &openlist_uri, Some(profil_id)).await;

                // Ensure no redundant duplicate openlist entry in track_liked
                let _ = sqlx::query("DELETE FROM track_liked WHERE profil_id = ? AND path = ?")
                    .bind(profil_id)
                    .bind(&openlist_uri)
                    .execute(&pool)
                    .await;

                success_count += 1;
                progress.success_count = success_count;
            } else {
                error_count += 1;
                progress.error_count = error_count;
            }
        } else {
            let err_msg = sync_res.error.unwrap_or_else(|| "未知错误".to_string());
            log::warn!("[liked_openlist_sync] Failed to sync song {} ({}): {}", candidate.netease_id, candidate.title, err_msg);
            error_count += 1;
            progress.error_count = error_count;

            if is_risk_control_error(&err_msg) {
                log::warn!("[liked_openlist_sync] Risk control detected! Cooling down for 30s...");
                progress.status = "waiting_backoff".to_string();
                progress.message = Some(format!("触发网易云风控冷却 (30秒): {}", err_msg));
                emit_liked_openlist_sync_progress(&app, &progress);

                for _ in 0..150 {
                    if LIKED_OPENLIST_SYNC_CANCEL.load(Ordering::SeqCst) { break; }
                    tokio::time::sleep(tokio::time::Duration::from_millis(200)).await;
                }
                continue;
            }
        }

        // Inter-song delay + jitter (2.5s - 3.5s) to avoid risk control
        if idx + 1 < total && !LIKED_OPENLIST_SYNC_CANCEL.load(Ordering::SeqCst) {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .subsec_nanos() as u64;
            let jitter_ms = nanos % 1000;
            let delay_ms = 2500 + jitter_ms;

            progress.status = "waiting_delay".to_string();
            emit_liked_openlist_sync_progress(&app, &progress);

            let slices = (delay_ms / 100) as usize;
            for _ in 0..slices {
                if LIKED_OPENLIST_SYNC_CANCEL.load(Ordering::SeqCst) { break; }
                tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
            }
        }
    }

    let cancelled = LIKED_OPENLIST_SYNC_CANCEL.load(Ordering::SeqCst);
    progress.running = false;
    progress.status = if cancelled { "cancelled".to_string() } else { "completed".to_string() };
    progress.message = Some(format!(
        "同步完成：成功 {} 首，跳过 {} 首，失败 {} 首",
        success_count, skipped_count, error_count
    ));
    emit_liked_openlist_sync_progress(&app, &progress);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_id_is_64_lower_hex() {
        let id = new_media_id();
        assert_eq!(id.len(), 64);
        assert!(id.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)));
    }

    #[test]
    fn config_patch_keeps_secrets_and_normalizes_root() {
        let mut raw = json!({
            "netease": { "base_url": "http://old:3000", "cookie": "MUSIC_U=secret" },
            "alist": { "base_url": "http://old:5244", "username": "admin", "password": "old-pass" },
            "music_root_path": "/nas/音乐"
        });
        let patch = json!({
            "netease": { "base_url": "http://new:3000", "cookie": null },
            "alist": { "base_url": "http://new:5244", "password": "" },
            "music_root_path": "other/music/"
        });
        apply_config_patch(&mut raw, &patch).unwrap();
        assert_eq!(raw["netease"]["base_url"], "http://new:3000");
        // null secret means "unchanged"; empty string means "clear".
        assert_eq!(raw["netease"]["cookie"], "MUSIC_U=secret");
        assert_eq!(raw["alist"]["password"], "");
        assert_eq!(raw["music_root_path"], "/other/music");
    }

    #[test]
    fn config_patch_rejects_bad_url_without_mutating() {
        let mut raw = json!({ "netease": { "base_url": "http://good:3000" } });
        let err = apply_config_patch(&mut raw, &json!({ "netease": { "base_url": "ftp://bad" } }));
        assert!(err.is_err());
        assert_eq!(raw["netease"]["base_url"], "http://good:3000");
    }

    #[test]
    fn liked_path_matches_encode_uri_component() {
        // encodeURIComponent leaves A-Z a-z 0-9 - _ . ! ~ * ' ( ) intact and
        // percent-encodes the rest as uppercase UTF-8 bytes.
        assert_eq!(
            liked_song_path(866018207, "走歌人18"),
            "netease://866018207/%E8%B5%B0%E6%AD%8C%E4%BA%BA18"
        );
        assert_eq!(
            liked_song_path(7, "Don't Stop (Now!)"),
            "netease://7/Don't%20Stop%20(Now!)"
        );
    }

    /// 真实迁移跑在内存库上：schema 与线上一致，测试不会因为手抄表结构而失真。
    async fn pool() -> sqlx::SqlitePool {
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./SQL/").run(&pool).await.expect("migrations");
        pool
    }

    fn song(id: u64, name: &str) -> Value {
        serde_json::json!({
            "id": id,
            "name": name,
            "ar": [{"name": "某歌手"}],
            "al": {"name": "某专辑", "picUrl": "http://p2.music.126.net/x.jpg"},
            "dt": 200000u64
        })
    }

    #[tokio::test]
    async fn mirror_liked_song_inserts_once_and_removes_by_id() {
        let pool = pool().await;
        let one = serde_json::json!({
            "id": 866018207u64,
            "name": "走歌人18",
            "ar": [{"name": "暗杠"}],
            "al": {"name": "走歌人", "picUrl": "http://p2.music.126.net/x.jpg"},
            "dt": 315000u64
        });

        let p1 = mirror_liked_song(&pool, 1, &one, None, ORIGIN_LOCAL).await.unwrap();
        let p2 = mirror_liked_song(&pool, 1, &one, None, ORIGIN_LOCAL).await.unwrap();
        assert_eq!(p1, p2, "same song must map to one stable path");

        let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM track_liked WHERE profil_id = 1")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(rows, 1, "mirror is idempotent (no duplicate on re-sync)");

        let (title, cover, dur): (String, Option<String>, f64) = sqlx::query_as(
            "SELECT lc.title, lc.thumbnail_path, lc.duration FROM track_liked tl JOIN library_cache lc ON lc.id = tl.library_cache_id WHERE tl.path = ?"
        ).bind(&p1).fetch_one(&pool).await.unwrap();
        assert_eq!(title, "走歌人18");
        assert_eq!(cover.as_deref(), Some("http://p2.music.126.net/x.jpg"));
        assert!((dur - 315.0).abs() < 0.001, "dt ms -> seconds");

        // 收藏一首歌同时也进了新三表（metadata / version），不是只有老表。
        let versions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM version WHERE uri = ?")
            .bind(&p1).fetch_one(&pool).await.unwrap();
        assert_eq!(versions, 1, "version.uri 指向同一个 path");
        let meta: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM metadata WHERE name = '走歌人18'")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(meta, 1, "metadata 里有这首歌");

        // unlike by id matches the netease://<id>/ prefix regardless of title encoding.
        let pattern = format!("netease://{}/%", 866018207u64);
        let removed = sqlx::query("DELETE FROM track_liked WHERE profil_id = 1 AND path LIKE ?")
            .bind(&pattern).execute(&pool).await.unwrap().rows_affected();
        assert_eq!(removed, 1, "unlike removes exactly the one mirrored row");
    }

    /// 顺序 = 同步顺序（最新在前），而不是 created_at ——
    /// 整表同步会把 created_at 写成同一秒，靠它排序等于没排序。
    #[tokio::test]
    async fn liked_order_follows_sync_rank() {
        let pool = pool().await;

        // likelist 顺序：最新红心的在最前。
        mirror_liked_song(&pool, 1, &song(3, "最新"), Some(0), ORIGIN_REMOTE).await.unwrap();
        mirror_liked_song(&pool, 1, &song(2, "中间"), Some(1), ORIGIN_REMOTE).await.unwrap();
        mirror_liked_song(&pool, 1, &song(1, "最早"), Some(2), ORIGIN_REMOTE).await.unwrap();

        let rows = crate::repository::playlist::track_liked_repository::TrackLikedRepository::find_all_by_profile(
            &pool, 1, Some(0),
        ).await.unwrap();
        let titres: Vec<&str> = rows.iter().map(|r| r.title.as_deref().unwrap_or("")).collect();
        assert_eq!(titres, vec!["最新", "中间", "最早"], "按同步顺序显示，最新在前");

        // 再同步一次不会打乱顺序。
        mirror_liked_song(&pool, 1, &song(3, "最新"), Some(0), ORIGIN_REMOTE).await.unwrap();
        let again = crate::repository::playlist::track_liked_repository::TrackLikedRepository::find_all_by_profile(
            &pool, 1, Some(0),
        ).await.unwrap();
        let titres: Vec<&str> = again.iter().map(|r| r.title.as_deref().unwrap_or("")).collect();
        assert_eq!(titres, vec!["最新", "中间", "最早"], "重复同步保持顺序");
    }

    /// 对账的三条铁律：本机点的心不删、墓碑不复活、账号里没了的才删。
    #[tokio::test]
    async fn reconcile_keeps_local_hearts_and_honours_tombstones() {
        let pool = pool().await;

        // 本机点心（服务端没记）—— 账号 likelist 里永远不会有它。
        let local_path = mirror_liked_song(&pool, 1, &song(900, "本机点心"), None, ORIGIN_LOCAL).await.unwrap();
        // 之前同步过、但账号里已经取消了的一首。
        mirror_liked_song(&pool, 1, &song(901, "账号里没了"), Some(9), ORIGIN_REMOTE).await.unwrap();
        // 本机取消过的一首（墓碑）—— 账号 likelist 里它还在。
        TrackLikedRepository::hide_like(&pool, &netease_like_prefix(902), 1).await.unwrap();

        // 账号当前 likelist：902（被本机取消过）+ 903（新红心）。
        let likelist = vec![song(902, "本机取消过"), song(903, "新红心")];
        let (total, removed) = reconcile_liked(&pool, 1, &likelist).await.unwrap();
        assert_eq!(removed, 1, "只删「账号里没了」的那一条");
        assert_eq!(total, 1, "只加回没被取消过的那一条");

        let paths: Vec<String> = sqlx::query_scalar(
            "SELECT path FROM track_liked WHERE profil_id = 1 ORDER BY COALESCE(sort_rank, id)",
        ).fetch_all(&pool).await.unwrap();
        assert!(paths.contains(&local_path), "本机点心必须留着");
        assert_eq!(paths.len(), 2, "本机点心 + 新红心，共两条");
        assert!(paths.iter().any(|p| p.starts_with("netease://903/")), "新红心入库");
        assert!(!paths.iter().any(|p| p.starts_with("netease://901/")), "账号里没了的被删");
        assert!(!paths.iter().any(|p| p.starts_with("netease://902/")), "墓碑不许复活");

        // 用户重新点 902 的心 ⇒ 墓碑清掉，下次对账能加回来。
        TrackLikedRepository::unhide_like(&pool, &netease_like_prefix(902), 1).await.unwrap();
        let (_, again) = reconcile_liked(&pool, 1, &likelist).await.unwrap();
        assert_eq!(again, 0);
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM track_liked WHERE path LIKE 'netease://902/%'")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(n, 1, "取消墓碑后能重新入库");
    }
}
