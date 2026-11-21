use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// `metadata` 表的一行：歌曲 / 歌手 / 专辑 / 播放列表四类共用。
///
/// 字段按类型含义不同，未用到的为 NULL：
/// - song：`album_name` / `singer_name` / `year` / `duration_ms` / `album_media_id` / `singer_media_id`
/// - album：`singer_name` / `year` / `description` / `cover_url`
/// - singer：`description` / `cover_url`
/// - playlist：`track_count` / `track_ids` / `description` / `cover_url`
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct MediaMetadata {
    pub media_id: String,
    // `r#type` 在 sqlx / serde 里都按列名 `type` / 字段名 "type" 处理。
    pub r#type: String,
    pub name: String,
    pub name_normalized: String,
    pub album_name: Option<String>,
    pub singer_name: Option<String>,
    pub album_media_id: Option<String>,
    pub singer_media_id: Option<String>,
    pub year: Option<i64>,
    pub description: Option<String>,
    pub track_count: Option<i64>,
    pub track_ids: Option<String>,
    pub duration_ms: Option<i64>,
    pub cover_url: Option<String>,
    pub cover_override: Option<String>,
    pub extra: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl MediaMetadata {
    /// 展示用封面：用户覆盖优先，其次来源封面。
    pub fn display_cover(&self) -> Option<&str> {
        self.cover_override.as_deref().filter(|s| !s.is_empty())
            .or_else(|| self.cover_url.as_deref().filter(|s| !s.is_empty()))
    }

    /// 有序曲目 media_id 列表（playlist 专用）。
    pub fn track_id_list(&self) -> Vec<String> {
        self.track_ids
            .as_deref()
            .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
            .unwrap_or_default()
    }
}

/// 写入 / 更新一条元数据时提供的字段。
///
/// `media_id` 由调用方按 `core::media_id` 的规则算好再传进来 ——
/// 仓库层不猜规则，避免两处实现走偏。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaMetadataUpsert {
    pub media_id: String,
    pub r#type: String,
    pub name: String,
    pub album_name: Option<String>,
    pub singer_name: Option<String>,
    pub album_media_id: Option<String>,
    pub singer_media_id: Option<String>,
    pub year: Option<i64>,
    pub description: Option<String>,
    pub track_count: Option<i64>,
    pub track_ids: Option<String>,
    pub duration_ms: Option<i64>,
    pub cover_url: Option<String>,
    pub extra: Option<String>,
}
