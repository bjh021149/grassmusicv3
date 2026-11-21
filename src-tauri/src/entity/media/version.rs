use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// `version` 表的一行：某首歌在某个位置的一份拷贝。
///
/// 一个 `media_id` 可以有多行 —— 同一首歌同时存在于本地磁盘、OpenList 和网易，
/// 三行共享同一个 `media_id`，`uri` 不同。
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct MediaVersion {
    pub id: i64,
    pub media_id: String,
    pub uri: String,
    /// local | openlist | alist | netease | other
    pub kind: String,
    pub format: Option<String>,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub size: Option<i64>,
    pub duration_ms: Option<i64>,
    pub source: Option<String>,
    pub version_label: Option<String>,
    pub is_primary: i64,
    pub created_at: DateTime<Utc>,
    pub last_seen_at: Option<DateTime<Utc>>,
}

/// 登记一个版本时提供的字段。`media_id` + `uri` 是唯一键。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaVersionUpsert {
    pub media_id: String,
    pub uri: String,
    pub kind: String,
    pub format: Option<String>,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub size: Option<i64>,
    pub duration_ms: Option<i64>,
    pub source: Option<String>,
    pub version_label: Option<String>,
    pub is_primary: bool,
}
