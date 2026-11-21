use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// 统一播放列表目录中的一行：一个本地或云端歌单的元数据。
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct PlaylistSource {
    pub id: i64,
    pub kind: String,
    pub remote_id: Option<String>,
    pub local_playlist_id: Option<i64>,
    pub name: String,
    pub description: Option<String>,
    pub cover_url: Option<String>,
    pub cover_override: Option<String>,
    pub track_count: i64,
    pub pinned: i64,
    pub position: i64,
    pub synced_at: Option<DateTime<Utc>>,
    pub extra: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: Option<DateTime<Utc>>,
}

/// 歌单曲目：点击打开歌单后 lazy 落库的一行。
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct PlaylistSourceTrack {
    pub id: i64,
    pub source_id: i64,
    pub path: String,
    pub sort_index: i64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover_url: Option<String>,
    pub duration: Option<f64>,
    pub extra: Option<String>,
    pub synced_at: DateTime<Utc>,
}

/// 新建/更新**云端**歌单元数据时写入的字段集合。
/// 本地歌单走 `register_local`，其 `local_playlist_id` 在此不参与。
#[derive(Debug, Clone, Default)]
pub struct PlaylistSourceUpsert {
    pub kind: String,
    pub remote_id: Option<String>,
    pub name: String,
    pub description: Option<String>,
    pub cover_url: Option<String>,
    pub track_count: i64,
    pub extra: Option<String>,
}
