use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// `userdata` 表的一行：某个用户对某个 `media_id` 产生的行为数据。
///
/// 它只描述「人做过什么」，不含任何媒体字段 —— 换来源、换封面都不影响它。
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct MediaUserData {
    pub media_id: String,
    pub profil_id: i64,
    pub view_count: i64,
    pub play_count: i64,
    pub position_ms: i64,
    pub duration_ms: Option<i64>,
    pub progress_updated_at: Option<DateTime<Utc>>,
    pub total_listen_ms: i64,
    pub first_viewed_at: Option<DateTime<Utc>>,
    pub last_viewed_at: Option<DateTime<Utc>>,
    pub first_played_at: Option<DateTime<Utc>>,
    pub last_played_at: Option<DateTime<Utc>>,
    pub extra: Option<String>,
}

impl MediaUserData {
    /// 播放进度百分比（0-100）。时长未知时返回 0。
    pub fn progress_percent(&self) -> f64 {
        match self.duration_ms {
            Some(d) if d > 0 => (self.position_ms as f64 / d as f64 * 100.0).clamp(0.0, 100.0),
            _ => 0.0,
        }
    }
}

/// 某个用户的行为汇总。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaUserDataStats {
    pub tracked: i64,
    pub total_views: i64,
    pub total_plays: i64,
    pub total_listen_ms: i64,
    /// 最近一次播放的 media_id（可能为 NULL）
    pub last_played_media_id: Option<String>,
}
