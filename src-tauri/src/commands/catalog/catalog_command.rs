//! 统一媒体模型的 IPC 入口：metadata / version / userdata。
//!
//! 命名与表一一对应，前端可以只看命令名就知道在动哪张表。

use serde_json::{json, Value};
use tauri::State;

use crate::core::media_id::MediaKind;
use crate::entity::media::metadata::{MediaMetadata, MediaMetadataUpsert};
use crate::entity::media::userdata::{MediaUserData, MediaUserDataStats};
use crate::entity::media::version::{MediaVersion, MediaVersionUpsert};
use crate::repository::media::metadata_repository::MetadataRepository;
use crate::repository::media::userdata_repository::UserdataRepository;
use crate::repository::media::version_repository::VersionRepository;
use crate::service::media::catalog_service;
use crate::state::AppState;

/// 按类型算 media_id（前端/工具对齐口径用）。
#[tauri::command]
pub fn catalog_media_id(
    kind: String,
    name: String,
    album: Option<String>,
    singer: Option<String>,
) -> Result<String, String> {
    let kind = MediaKind::from_str(&kind).ok_or_else(|| format!("未知类型: {kind}"))?;
    Ok(kind.media_id(&name, album.as_deref().unwrap_or(""), singer.as_deref().unwrap_or("")))
}

#[tauri::command]
pub async fn catalog_metadata_get(
    state: State<'_, AppState>,
    media_id: String,
) -> Result<Option<MediaMetadata>, String> {
    MetadataRepository::get(&state.pool, &media_id)
        .await
        .map_err(|e| format!("metadata get: {e}"))
}

#[tauri::command]
pub async fn catalog_metadata_search(
    state: State<'_, AppState>,
    q: String,
    kind: Option<String>,
    limit: Option<i64>,
) -> Result<Vec<MediaMetadata>, String> {
    MetadataRepository::search(&state.pool, &q, kind.as_deref(), limit.unwrap_or(30).clamp(1, 200))
        .await
        .map_err(|e| format!("metadata search: {e}"))
}

#[tauri::command]
pub async fn catalog_metadata_list(
    state: State<'_, AppState>,
    kind: String,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<Vec<MediaMetadata>, String> {
    MetadataRepository::list_by_type(
        &state.pool,
        &kind,
        limit.unwrap_or(50).clamp(1, 500),
        offset.unwrap_or(0).max(0),
    )
    .await
    .map_err(|e| format!("metadata list: {e}"))
}

/// 通用写入：`media_id` 留空时按 `type` + 名称自动算。
#[tauri::command]
pub async fn catalog_metadata_upsert(
    state: State<'_, AppState>,
    record: Value,
) -> Result<MediaMetadata, String> {
    let mut data: MediaMetadataUpsert =
        serde_json::from_value(record).map_err(|e| format!("metadata payload: {e}"))?;
    let kind = MediaKind::from_str(&data.r#type).ok_or_else(|| format!("未知类型: {}", data.r#type))?;
    if data.media_id.trim().is_empty() {
        data.media_id = kind.media_id(
            &data.name,
            data.album_name.as_deref().unwrap_or(""),
            data.singer_name.as_deref().unwrap_or(""),
        );
    }
    MetadataRepository::upsert(&state.pool, &data)
        .await
        .map_err(|e| format!("metadata upsert: {e}"))
}

#[tauri::command]
pub async fn catalog_metadata_set_cover(
    state: State<'_, AppState>,
    media_id: String,
    cover: Option<String>,
) -> Result<u64, String> {
    MetadataRepository::set_cover_override(&state.pool, &media_id, cover.as_deref())
        .await
        .map_err(|e| format!("metadata cover: {e}"))
}

#[tauri::command]
pub async fn catalog_metadata_delete(state: State<'_, AppState>, media_id: String) -> Result<u64, String> {
    MetadataRepository::delete(&state.pool, &media_id)
        .await
        .map_err(|e| format!("metadata delete: {e}"))
}

/// 登记 / 刷新一个播放列表：名字、简介、封面、有序曲目。
///
/// `track_ids` 传 media_id 列表；曲目数量由列表长度决定，不另外传 ——
/// 两个来源（手动传的数量和实际条目）迟早会不一致。
#[tauri::command]
pub async fn catalog_playlist_upsert(
    state: State<'_, AppState>,
    name: String,
    description: Option<String>,
    cover_url: Option<String>,
    track_ids: Option<Vec<String>>,
    profil_id: Option<i64>,
) -> Result<MediaMetadata, String> {
    let tracks = track_ids.unwrap_or_default();
    let row = catalog_service::upsert_playlist(&state.pool, &name, description, cover_url, &tracks)
        .await
        .map_err(|e| format!("playlist upsert: {e}"))?;

    // 打开歌单即记一次浏览。
    let _ = catalog_service::record_view(&state.pool, &row.media_id, profil_id.unwrap_or(1)).await;
    Ok(row)
}

#[tauri::command]
pub async fn catalog_playlist_set_tracks(
    state: State<'_, AppState>,
    media_id: String,
    track_ids: Vec<String>,
) -> Result<MediaMetadata, String> {
    MetadataRepository::set_playlist_tracks(&state.pool, &media_id, &track_ids)
        .await
        .map_err(|e| format!("playlist tracks: {e}"))
}

#[tauri::command]
pub async fn catalog_version_add(
    state: State<'_, AppState>,
    payload: Value,
) -> Result<MediaVersion, String> {
    let data: MediaVersionUpsert =
        serde_json::from_value(payload).map_err(|e| format!("version payload: {e}"))?;
    if data.media_id.trim().is_empty() || data.uri.trim().is_empty() {
        return Err("version 需要 media_id 与 uri".to_string());
    }
    VersionRepository::add(&state.pool, &data)
        .await
        .map_err(|e| format!("version add: {e}"))
}

#[tauri::command]
pub async fn catalog_versions(
    state: State<'_, AppState>,
    media_id: String,
) -> Result<Vec<MediaVersion>, String> {
    VersionRepository::list_for(&state.pool, &media_id)
        .await
        .map_err(|e| format!("versions: {e}"))
}

#[tauri::command]
pub async fn catalog_versions_for_path(
    state: State<'_, AppState>,
    path: String,
) -> Result<Vec<MediaVersion>, String> {
    if path.trim().is_empty() {
        return Ok(vec![]);
    }
    if let Some(v) = VersionRepository::find_by_uri(&state.pool, &path).await.map_err(|e| format!("version uri: {e}"))? {
        return VersionRepository::list_for(&state.pool, &v.media_id).await.map_err(|e| format!("versions: {e}"));
    }
    if let Some(mid) = crate::service::media::catalog_service::ensure_for_path(&state.pool, &path).await.map_err(|e| format!("ensure: {e}"))? {
        return VersionRepository::list_for(&state.pool, &mid).await.map_err(|e| format!("versions: {e}"));
    }
    Ok(vec![])
}

#[tauri::command]
pub async fn catalog_version_set_primary(
    state: State<'_, AppState>,
    id: i64,
) -> Result<Option<MediaVersion>, String> {
    VersionRepository::set_primary(&state.pool, id)
        .await
        .map_err(|e| format!("version primary: {e}"))
}

#[tauri::command]
pub async fn catalog_version_remove(state: State<'_, AppState>, id: i64) -> Result<bool, String> {
    VersionRepository::remove(&state.pool, id)
        .await
        .map_err(|e| format!("version remove: {e}"))
}

/// 路径 → media_id（不认路时返回 null）。调试与「先预热再播放」用。
#[tauri::command]
pub async fn catalog_ensure_path(state: State<'_, AppState>, path: String) -> Result<Option<String>, String> {
    catalog_service::ensure_for_path(&state.pool, &path)
        .await
        .map_err(|e| format!("catalog ensure: {e}"))
}

/// 「浏览一首歌」：先按网易 song 对象补齐 metadata 行，再记一次 view。
///
/// 这两步必须在一起 —— 只记 view 会因为 metadata 不存在而失效，
/// 只补 metadata 又漏掉了浏览统计。
#[tauri::command]
pub async fn catalog_song_view(
    state: State<'_, AppState>,
    song: Value,
    profil_id: Option<i64>,
) -> Result<Option<MediaUserData>, String> {
    let facts = catalog_service::facts_from_netease_song(&song, None);
    let media_id = catalog_service::upsert_song(&state.pool, &facts)
        .await
        .map_err(|e| format!("song view: {e}"))?
        .ok_or_else(|| "song 缺少歌名，无法构成 media_id".to_string())?;
    Ok(catalog_service::record_view(&state.pool, &media_id, profil_id.unwrap_or(1)).await)
}

// ── userdata ──────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn catalog_userdata_get(
    state: State<'_, AppState>,
    media_id: String,
    profil_id: i64,
) -> Result<Option<MediaUserData>, String> {
    UserdataRepository::get(&state.pool, &media_id, profil_id)
        .await
        .map_err(|e| format!("userdata get: {e}"))
}

#[tauri::command]
pub async fn catalog_userdata_record_view(
    state: State<'_, AppState>,
    media_id: String,
    profil_id: Option<i64>,
) -> Result<Option<MediaUserData>, String> {
    UserdataRepository::record_view(&state.pool, &media_id, profil_id.unwrap_or(1))
        .await
        .map_err(|e| format!("userdata view: {e}"))
}

#[tauri::command]
pub async fn catalog_userdata_record_play(
    state: State<'_, AppState>,
    media_id: String,
    profil_id: Option<i64>,
) -> Result<Option<MediaUserData>, String> {
    UserdataRepository::record_play(&state.pool, &media_id, profil_id.unwrap_or(1))
        .await
        .map_err(|e| format!("userdata play: {e}"))
}

#[tauri::command]
pub async fn catalog_userdata_save_progress(
    state: State<'_, AppState>,
    media_id: String,
    profil_id: Option<i64>,
    position_ms: i64,
    duration_ms: Option<i64>,
    listened_ms: Option<i64>,
) -> Result<Option<MediaUserData>, String> {
    UserdataRepository::save_progress(
        &state.pool,
        &media_id,
        profil_id.unwrap_or(1),
        position_ms,
        duration_ms,
        listened_ms.unwrap_or(0),
    )
    .await
    .map_err(|e| format!("userdata progress: {e}"))
}

#[tauri::command]
pub async fn catalog_userdata_stats(
    state: State<'_, AppState>,
    profil_id: i64,
) -> Result<MediaUserDataStats, String> {
    UserdataRepository::stats(&state.pool, profil_id)
        .await
        .map_err(|e| format!("userdata stats: {e}"))
}

/// 最常播放 / 最近播放 / 最近浏览。`mode` = top | recent_played | recent_viewed。
#[tauri::command]
pub async fn catalog_userdata_list(
    state: State<'_, AppState>,
    profil_id: i64,
    mode: Option<String>,
    limit: Option<i64>,
) -> Result<Vec<Value>, String> {
    let limit = limit.unwrap_or(50).clamp(1, 500);
    let rows = match mode.as_deref().unwrap_or("top") {
        "recent_played" => UserdataRepository::recent_played(&state.pool, profil_id, limit).await,
        "recent_viewed" => UserdataRepository::recent_viewed(&state.pool, profil_id, limit).await,
        _ => UserdataRepository::top_played(&state.pool, profil_id, limit).await,
    }
    .map_err(|e| format!("userdata list: {e}"))?;

    let ids: Vec<String> = rows.iter().map(|r| r.media_id.clone()).collect();
    let metas = MetadataRepository::get_many(&state.pool, &ids)
        .await
        .map_err(|e| format!("userdata metadata: {e}"))?;
    let by_id: std::collections::HashMap<String, MediaMetadata> =
        metas.into_iter().map(|m| (m.media_id.clone(), m)).collect();

    Ok(rows
        .into_iter()
        .map(|ud| {
            let meta = by_id.get(&ud.media_id);
            json!({
                "media_id": ud.media_id,
                "userdata": ud,
                "name": meta.map(|m| m.name.clone()),
                "type": meta.map(|m| m.r#type.clone()),
                "cover": meta.and_then(|m| m.display_cover().map(|s| s.to_string())),
            })
        })
        .collect())
}

#[tauri::command]
pub async fn catalog_userdata_clear(
    state: State<'_, AppState>,
    media_id: String,
    profil_id: i64,
) -> Result<u64, String> {
    UserdataRepository::clear(&state.pool, &media_id, profil_id)
        .await
        .map_err(|e| format!("userdata clear: {e}"))
}
