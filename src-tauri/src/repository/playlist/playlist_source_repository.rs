use serde_json::Value;
use sqlx::SqlitePool;

use crate::entity::playlist::playlist_source::{PlaylistSource, PlaylistSourceTrack, PlaylistSourceUpsert};

pub struct PlaylistSourceRepository;

impl PlaylistSourceRepository {
    /// 登记/刷新一个云端歌单的元数据。
    /// 注意：`cover_override` 与 `pinned` 是用户本地状态，**不**被同步覆盖。
    pub async fn upsert_remote<'e, E>(exec: E, data: &PlaylistSourceUpsert) -> Result<PlaylistSource, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        sqlx::query_as::<_, PlaylistSource>(
            r#"
            INSERT INTO playlist_sources
                (kind, remote_id, name, description, cover_url, track_count, extra, synced_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP)
            ON CONFLICT(kind, remote_id) DO UPDATE SET
                name        = excluded.name,
                description = excluded.description,
                cover_url   = excluded.cover_url,
                track_count = excluded.track_count,
                extra       = excluded.extra,
                synced_at   = CURRENT_TIMESTAMP,
                updated_at  = CURRENT_TIMESTAMP
            RETURNING *
            "#,
        )
        .bind(&data.kind)
        .bind(&data.remote_id)
        .bind(&data.name)
        .bind(&data.description)
        .bind(&data.cover_url)
        .bind(data.track_count)
        .bind(&data.extra)
        .fetch_one(exec)
        .await
    }

    /// 列出统一歌单目录，`kind` 为 Some 时过滤来源。
    pub async fn list<'e, E>(exec: E, kind: Option<&str>) -> Result<Vec<PlaylistSource>, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        match kind {
            Some(k) => sqlx::query_as::<_, PlaylistSource>(
                "SELECT * FROM playlist_sources WHERE kind = ? ORDER BY pinned DESC, position ASC, id ASC",
            )
            .bind(k)
            .fetch_all(exec)
            .await,
            None => sqlx::query_as::<_, PlaylistSource>(
                "SELECT * FROM playlist_sources ORDER BY pinned DESC, position ASC, id ASC",
            )
            .fetch_all(exec)
            .await,
        }
    }

    /// 按云端 id 查已登记的目录行（云端歌单详情页用它定位 source）。
    pub async fn find_by_remote<'e, E>(exec: E, kind: &str, remote_id: &str) -> Result<Option<PlaylistSource>, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        sqlx::query_as::<_, PlaylistSource>("SELECT * FROM playlist_sources WHERE kind = ? AND remote_id = ?")
            .bind(kind)
            .bind(remote_id)
            .fetch_optional(exec)
            .await
    }

    /// 按云端 id 删除已登记的目录行（取消收藏时使用）。
    pub async fn delete_by_remote<'e, E>(exec: E, kind: &str, remote_id: &str) -> Result<bool, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        let rows = sqlx::query("DELETE FROM playlist_sources WHERE kind = ? AND remote_id = ?")
            .bind(kind)
            .bind(remote_id)
            .execute(exec)
            .await?;
        Ok(rows.rows_affected() > 0)
    }

    /// 清空某歌单已缓存的曲目（用于曲目变更后重新拉取）。
    pub async fn clear_tracks<'e, E>(exec: E, source_id: i64) -> Result<(), sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        sqlx::query("DELETE FROM playlist_source_tracks WHERE source_id = ?")
            .bind(source_id)
            .execute(exec)
            .await?;
        Ok(())
    }

    /// 把本地歌单登记进统一目录（`kind='local'`，`local_playlist_id` 指向 `playlists.id`）。
    /// 显式「先查再插/更新」：`(kind, local_playlist_id)` 是部分唯一索引，直接拿它做
    /// `ON CONFLICT` 目标在部分索引上易踩坑；此路径调用频率低，稳比省一次查询重要。
    pub async fn register_local(
        pool: &SqlitePool,
        local_playlist_id: i64,
        name: &str,
        description: Option<&str>,
        cover_url: Option<&str>,
        track_count: i64,
    ) -> Result<PlaylistSource, sqlx::Error> {
        if let Some(row) = sqlx::query_as::<_, PlaylistSource>(
            "SELECT * FROM playlist_sources WHERE kind = 'local' AND local_playlist_id = ?",
        )
        .bind(local_playlist_id)
        .fetch_optional(pool)
        .await?
        {
            sqlx::query_as::<_, PlaylistSource>(
                r#"
                UPDATE playlist_sources
                   SET name = ?, description = ?, cover_url = ?, track_count = ?,
                       updated_at = CURRENT_TIMESTAMP
                 WHERE id = ?
                RETURNING *
                "#,
            )
            .bind(name)
            .bind(description)
            .bind(cover_url)
            .bind(track_count)
            .bind(row.id)
            .fetch_one(pool)
            .await
        } else {
            sqlx::query_as::<_, PlaylistSource>(
                r#"
                INSERT INTO playlist_sources
                    (kind, remote_id, local_playlist_id, name, description, cover_url, track_count)
                VALUES ('local', NULL, ?, ?, ?, ?, ?)
                RETURNING *
                "#,
            )
            .bind(local_playlist_id)
            .bind(name)
            .bind(description)
            .bind(cover_url)
            .bind(track_count)
            .fetch_one(pool)
            .await
        }
    }

    pub async fn set_pin<'e, E>(exec: E, id: i64, pinned: bool) -> Result<(), sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        sqlx::query("UPDATE playlist_sources SET pinned = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?")
            .bind(if pinned { 1 } else { 0 })
            .bind(id)
            .execute(exec)
            .await
            .map(|_| ())
    }

    /// `cover` 为 None 时清除覆盖，回退到原始 `cover_url`。
    pub async fn set_cover_override<'e, E>(exec: E, id: i64, cover: Option<&str>) -> Result<(), sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        sqlx::query("UPDATE playlist_sources SET cover_override = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?")
            .bind(cover)
            .bind(id)
            .execute(exec)
            .await
            .map(|_| ())
    }

    /// 曲目是否已 lazy 入库（用于判断是否需要重新拉取）。
    pub async fn tracks_synced<'e, E>(exec: E, source_id: i64) -> Result<bool, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM playlist_source_tracks WHERE source_id = ?")
            .bind(source_id)
            .fetch_one(exec)
            .await?;
        Ok(n > 0)
    }

    /// 列出某歌单已 lazy 入库的曲目。
    pub async fn list_tracks(pool: &SqlitePool, source_id: i64) -> Result<Vec<PlaylistSourceTrack>, sqlx::Error> {
        sqlx::query_as::<_, PlaylistSourceTrack>(
            "SELECT * FROM playlist_source_tracks WHERE source_id = ? ORDER BY sort_index ASC, id ASC",
        )
        .bind(source_id)
        .fetch_all(pool)
        .await
    }
}

/// lazy 入库一首歌单曲目的输入。
#[derive(Debug, Clone)]
pub struct PlaylistSourceTrackInput {
    pub path: String,
    pub sort_index: i64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover_url: Option<String>,
    pub duration: Option<f64>,
    pub extra: Option<String>,
}

/// 一次性把曲目写入（先清后插，单条 INSERT 循环）。
pub async fn write_tracks(pool: &SqlitePool, source_id: i64, tracks: &[PlaylistSourceTrackInput]) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM playlist_source_tracks WHERE source_id = ?")
        .bind(source_id)
        .execute(&mut *tx)
        .await?;
    for t in tracks {
        sqlx::query(
            r#"
            INSERT INTO playlist_source_tracks
                (source_id, path, sort_index, title, artist, album, cover_url, duration, extra)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(source_id, path) DO UPDATE SET
                sort_index = excluded.sort_index,
                title       = excluded.title,
                artist      = excluded.artist,
                album       = excluded.album,
                cover_url   = excluded.cover_url,
                duration    = excluded.duration,
                extra       = excluded.extra,
                synced_at   = CURRENT_TIMESTAMP
            "#,
        )
        .bind(source_id)
        .bind(&t.path)
        .bind(t.sort_index)
        .bind(&t.title)
        .bind(&t.artist)
        .bind(&t.album)
        .bind(&t.cover_url)
        .bind(t.duration)
        .bind(&t.extra)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// 供命令层读取 extra（完整歌曲对象）用。
pub fn song_from_extra(extra: Option<&str>) -> Option<Value> {
    extra.and_then(|s| serde_json::from_str::<Value>(s).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./SQL/").run(&pool).await.expect("migrations");
        pool
    }

    fn remote(id: &str, name: &str) -> PlaylistSourceUpsert {
        PlaylistSourceUpsert {
            kind: "netease".into(),
            remote_id: Some(id.into()),
            name: name.into(),
            description: None,
            cover_url: Some("http://cover/orig.jpg".into()),
            track_count: 3,
            extra: Some(r#"{"specialType":5}"#.into()),
        }
    }

    #[tokio::test]
    async fn upsert_is_idempotent_and_preserves_local_state() {
        let p = pool().await;
        let a = PlaylistSourceRepository::upsert_remote(&p, &remote("42", "Liked")).await.unwrap();
        // 本地状态：置顶 + 改封面。
        PlaylistSourceRepository::set_pin(&p, a.id, true).await.unwrap();
        PlaylistSourceRepository::set_cover_override(&p, a.id, Some("/local.jpg")).await.unwrap();

        // 再次同步同一云端歌单：改名不改本地状态。
        let b = PlaylistSourceRepository::upsert_remote(&p, &remote("42", "Liked v2")).await.unwrap();
        assert_eq!(a.id, b.id, "same remote id must reuse the row");
        assert_eq!(b.name, "Liked v2");
        assert_eq!(b.pinned, 1, "pin must survive a metadata sync");
        assert_eq!(b.cover_override.as_deref(), Some("/local.jpg"), "cover override must survive");
        assert_eq!(b.cover_url.as_deref(), Some("http://cover/orig.jpg"));

        // 清除覆盖回退到原始封面。
        PlaylistSourceRepository::set_cover_override(&p, a.id, None).await.unwrap();
        let c = PlaylistSourceRepository::find_by_remote(&p, "netease", "42").await.unwrap().unwrap();
        assert_eq!(c.cover_override, None);

        // 目录只登记了一行。
        assert_eq!(PlaylistSourceRepository::list(&p, Some("netease")).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn lazy_tracks_roundtrip() {
        let p = pool().await;
        let s = PlaylistSourceRepository::upsert_remote(&p, &remote("7", "Mix")).await.unwrap();

        assert!(!PlaylistSourceRepository::tracks_synced(&p, s.id).await.unwrap());

        let input = vec![
            PlaylistSourceTrackInput {
                path: "netease://1/a".into(),
                sort_index: 0,
                title: Some("A".into()),
                artist: Some("X".into()),
                album: Some("Al".into()),
                cover_url: Some("http://c/1.jpg".into()),
                duration: Some(120.0),
                extra: Some(r#"{"id":1,"name":"A"}"#.into()),
            },
            PlaylistSourceTrackInput {
                path: "netease://2/b".into(),
                sort_index: 1,
                title: Some("B".into()),
                artist: None,
                album: None,
                cover_url: None,
                duration: Some(90.0),
                extra: Some(r#"{"id":2,"name":"B"}"#.into()),
            },
        ];
        write_tracks(&p, s.id, &input).await.unwrap();

        assert!(PlaylistSourceRepository::tracks_synced(&p, s.id).await.unwrap());
        let rows = PlaylistSourceRepository::list_tracks(&p, s.id).await.unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].path, "netease://1/a");
        assert_eq!(rows[1].sort_index, 1);
        // extra 能还原回歌曲对象。
        let song = song_from_extra(rows[0].extra.as_deref()).unwrap();
        assert_eq!(song["name"], "A");

        // 重新写入（刷新）应整单替换，不残留旧行。
        write_tracks(&p, s.id, &input[..1]).await.unwrap();
        assert_eq!(PlaylistSourceRepository::list_tracks(&p, s.id).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn register_local_is_idempotent() {
        let p = pool().await;
        // 外键要求本地歌单真实存在（迁移已插入默认 profile，id=1）。
        sqlx::query("INSERT INTO playlists (id, profil_id, name) VALUES (5, 1, 'Mine')")
            .execute(&p)
            .await
            .unwrap();
        let a = PlaylistSourceRepository::register_local(&p, 5, "Mine", Some("d"), None, 2).await.unwrap();
        let b = PlaylistSourceRepository::register_local(&p, 5, "Mine v2", None, Some("/c.jpg"), 4).await.unwrap();
        assert_eq!(a.id, b.id);
        assert_eq!(b.name, "Mine v2");
        assert_eq!(b.track_count, 4);
        assert_eq!(b.kind, "local");
        assert_eq!(PlaylistSourceRepository::list(&p, Some("local")).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn test_delete_by_remote_and_clear_tracks() {
        let p = pool().await;
        let a = PlaylistSourceRepository::upsert_remote(&p, &remote("106697785", "Jay")).await.unwrap();

        let tracks = vec![
            PlaylistSourceTrackInput {
                path: "netease://1/song1".into(),
                sort_index: 0,
                title: Some("Song 1".into()),
                artist: Some("Jay".into()),
                album: None,
                cover_url: None,
                duration: Some(180.0),
                extra: None,
            }
        ];
        write_tracks(&p, a.id, &tracks).await.unwrap();
        assert!(PlaylistSourceRepository::tracks_synced(&p, a.id).await.unwrap());

        PlaylistSourceRepository::clear_tracks(&p, a.id).await.unwrap();
        assert!(!PlaylistSourceRepository::tracks_synced(&p, a.id).await.unwrap());

        let deleted = PlaylistSourceRepository::delete_by_remote(&p, "netease", "106697785").await.unwrap();
        assert!(deleted);
        let found = PlaylistSourceRepository::find_by_remote(&p, "netease", "106697785").await.unwrap();
        assert!(found.is_none());
    }
}
