use crate::entity::playlist::playlist::TrackRefRow;
use crate::{entity::playlist::track_liked::TrackLiked, mapper::playlist::liked::track_liked_view::TrackLikedView};
use sqlx::SqlitePool;
use std::collections::HashSet;

/// 本机点的心：还没被云端确认过（离线、写失败、或写后对账尚未跑），对账要保留。
pub const ORIGIN_LOCAL: &str = "local";
/// 账号 likelist 确认过的红心：账号里没了才可以删。
pub const ORIGIN_REMOTE: &str = "remote";

pub struct TrackLikedRepository;

impl TrackLikedRepository {

    pub async fn insert_track_liked<'e, E>(
        exec: E,
        path: &str,
        profil_id: i64,
        library_cache_id: Option<i64>
    ) -> Result<TrackLiked, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>
    {

        let result: TrackLiked = sqlx::query_as::<_, TrackLiked>(
            r#"
            INSERT INTO track_liked (
                path,
                profil_id,
                library_cache_id,
                created_at,
                source_id,
                sort_rank,
                origin
            )
            -- 序号越小越新：新点的心插到最前（当前最小值 - 1），
            -- 而不是靠 created_at —— 一次批量同步会把整列写成同一秒。
            VALUES (?1, ?2, ?3, CURRENT_TIMESTAMP, ?4,
                    (SELECT COALESCE(MIN(sort_rank), 0) - 1 FROM track_liked WHERE profil_id = ?2),
                    ?5)

            ON CONFLICT(path, profil_id)
            DO NOTHING

            RETURNING *
            "#
        )
        .bind(path)
        .bind(profil_id)
        .bind(library_cache_id)
        .bind(crate::core::remote::source_of(path))
        .bind(ORIGIN_LOCAL)
        .fetch_one(exec)
        .await?;

        Ok(result)

    }


    /// `source` : celle à garder ; `None` : toutes les sources actives.
    pub async fn find_all_by_profile<'e, E>(
        exec: E,
        profil_id: i64,
        source: Option<i64>,
    ) -> Result<Vec<TrackLikedView>, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>
    {
        let sql = format!(
            r#"
                SELECT
                tl.id,
                tl.created_at  AS liked_at,
                tl.path,
                lc.id          AS library_cache_id,
                lc.title,
                lc.artist,
                lc.album,
                lc.duration,
                lc.thumbnail_path,
                lc.bits_per_sample,
                lc.audio_format,
                lc.mime_type
                FROM track_liked tl
                LEFT JOIN library_cache lc ON lc.id = tl.library_cache_id
                WHERE profil_id = ?1 {}
                -- 去重：若该 openlist 歌曲已存在其它形式（如 netease）的红心记录，不重复返回
                AND NOT (
                    tl.path LIKE 'openlist://%'
                    AND (
                        EXISTS (
                            SELECT 1 FROM version v_open
                            JOIN version v_alt ON v_open.media_id = v_alt.media_id
                            JOIN track_liked tl2 ON tl2.path = v_alt.uri AND tl2.profil_id = tl.profil_id
                            WHERE v_open.uri = tl.path AND tl2.path != tl.path
                        )
                        OR EXISTS (
                            SELECT 1 FROM track_liked tl2
                            JOIN library_tracks lt2 ON lt2.file_id IN (SELECT id FROM library_files WHERE path = tl2.path)
                            JOIN library_tracks lt1 ON lt1.file_id IN (SELECT id FROM library_files WHERE path = tl.path)
                            WHERE tl2.profil_id = tl.profil_id AND tl2.id != tl.id AND lt2.title_normalized = lt1.title_normalized
                        )
                    )
                )
                -- 顺序 = 红心顺序（最新在前）：`sort_rank` 小的在前，缺省回落到 id。
                -- 不再用 created_at：整表同步会让它全部并列，等于没排序。
                ORDER BY COALESCE(tl.sort_rank, tl.id) ASC, tl.id ASC
            "#,
            if source.is_some() { "AND tl.source_id = ?2".to_string() } else { format!("AND {}", crate::core::remote::enabled_source("tl.source_id")) }
        );
        let mut query = sqlx::query_as::<_, TrackLikedView>(sqlx::AssertSqlSafe(sql)).bind(profil_id);
        if let Some(s) = source {
            query = query.bind(s);
        }
        let results = query.fetch_all(exec).await?;

        Ok(results)
    }

    pub async fn remove_track_liked<'e, E>(
        exec: E,
        path: &str,
        profil_id: i64
    ) -> Result<u64, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>
    {

        let done = sqlx::query(
                    r#"
                    DELETE FROM track_liked
                    WHERE path = ?1
                    AND profil_id = ?2
                    "#
                )
                .bind(path)
                .bind(profil_id)
                .execute(exec)
                .await?;

        Ok(done.rows_affected())
    }

    /// J'aime venu du serveur (source : le serveur lui-même) ; rend 1 s'il est nouveau.
    pub async fn like_from_server<'e, E>(exec: E, path: &str, profil_id: i64, server_id: i64) -> Result<u64, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        sqlx::query(
            "INSERT INTO track_liked (path, profil_id, library_cache_id, source_id, sort_rank)
             VALUES (?1, ?2, (SELECT id FROM library_cache WHERE path = ?1), ?3,
                     (SELECT COALESCE(MIN(sort_rank), 0) - 1 FROM track_liked WHERE profil_id = ?2))
             ON CONFLICT(path, profil_id) DO NOTHING",
        )
        .bind(path)
        .bind(profil_id)
        .bind(server_id)
        .execute(exec)
        .await
        .map(|r| r.rows_affected())
    }

    /// Titres aimés du profil pour un export, chemin toujours présent (le fichier peut avoir disparu).
    pub async fn track_refs<'e, E>(exec: E, profil_id: i64) -> Result<Vec<TrackRefRow>, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        sqlx::query_as(
            "SELECT tl.path, lc.title, lc.artist, lc.album, lc.duration
               FROM track_liked tl
          LEFT JOIN library_cache lc ON lc.id = tl.library_cache_id
              WHERE tl.profil_id = ?
           ORDER BY COALESCE(tl.sort_rank, tl.id), tl.id",
        )
        .bind(profil_id)
        .fetch_all(exec)
        .await
    }

    /// Comme `insert_track_liked`, sans erreur si le titre est déjà aimé.
    /// `origin` : `ORIGIN_LOCAL`（本机点的）或 `ORIGIN_REMOTE`（账号确认过的）。
    pub async fn insert_if_absent<'e, E>(exec: E, path: &str, profil_id: i64, library_cache_id: Option<i64>, origin: &str) -> Result<(), sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        sqlx::query(
            "INSERT OR IGNORE INTO track_liked (profil_id, path, library_cache_id, source_id, sort_rank, origin)
             VALUES (?1, ?2, ?3, ?4,
                     (SELECT COALESCE(MIN(sort_rank), 0) - 1 FROM track_liked WHERE profil_id = ?1),
                     ?5)",
        )
            .bind(profil_id)
            .bind(path)
            .bind(library_cache_id)
            .bind(crate::core::remote::source_of(path))
            .bind(origin)
            .execute(exec)
            .await
            .map(|_| ())
    }

    /// 给一行写显式序号（云端同步按返回顺序 0,1,2… 重排时用），
    /// 同时把它标成 `origin='remote'` —— 顺序和对账的「来源」是同一件事：
    /// 只有 likelist 里出现过的行，才允许在下次对账时因「账号里没了」被删。
    pub async fn set_rank<'e, E>(exec: E, path: &str, profil_id: i64, rank: i64) -> Result<(), sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        sqlx::query("UPDATE track_liked SET sort_rank = ?1, origin = ?4 WHERE profil_id = ?2 AND path = ?3")
            .bind(rank)
            .bind(profil_id)
            .bind(path)
            .bind(ORIGIN_REMOTE)
            .execute(exec)
            .await
            .map(|_| ())
    }

    /// 对账删除：**只删服务端确认过的行**（`origin='remote'`）且账号里已经没有的。
    ///
    /// `origin='local'` 的行是本机点的心但云端还没确认过（离线/写失败）。
    /// 一旦下次同步在 likelist 里看到它，`set_rank` 会把它升成 remote，
    /// 之后才允许被这条规则删 —— 否则离线时点的红心会每次重启丢一次。
    pub async fn remove_stale_remote(
        pool: &SqlitePool,
        profil_id: i64,
        keep: &HashSet<String>,
    ) -> Result<u64, sqlx::Error> {
        let existing: Vec<String> = sqlx::query_scalar(
            "SELECT path FROM track_liked
              WHERE profil_id = ? AND origin = ? AND path LIKE 'netease://%'",
        )
        .bind(profil_id)
        .bind(ORIGIN_REMOTE)
        .fetch_all(pool)
        .await?;

        let mut removed = 0u64;
        for path in existing {
            if keep.contains(&path) {
                continue;
            }
            removed += sqlx::query("DELETE FROM track_liked WHERE profil_id = ? AND path = ?")
                .bind(profil_id)
                .bind(&path)
                .execute(pool)
                .await?
                .rows_affected();
        }
        Ok(removed)
    }

    /// 记一条墓碑：本机取消过的红心，对账时跳过（服务端 likelist 里它还留着）。
    /// `path` 传 `netease://<id>/` 这种**只到 id 段的前缀**，标题编码不同也认得出。
    pub async fn hide_like<'e, E>(exec: E, path: &str, profil_id: i64) -> Result<(), sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        sqlx::query("INSERT OR IGNORE INTO track_liked_hidden (profil_id, path) VALUES (?1, ?2)")
            .bind(profil_id)
            .bind(path)
            .execute(exec)
            .await
            .map(|_| ())
    }

    /// 用户重新点了心：清掉墓碑，让它能再进本地表。
    pub async fn unhide_like<'e, E>(exec: E, path: &str, profil_id: i64) -> Result<(), sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        sqlx::query("DELETE FROM track_liked_hidden WHERE profil_id = ?1 AND path = ?2")
            .bind(profil_id)
            .bind(path)
            .execute(exec)
            .await
            .map(|_| ())
    }

    /// 本机取消过的红心前缀集合（`netease://<id>/`）。对账前读一次。
    pub async fn hidden_like_prefixes<'e, E>(exec: E, profil_id: i64) -> Result<HashSet<String>, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
    {
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT path FROM track_liked_hidden WHERE profil_id = ?",
        )
        .bind(profil_id)
        .fetch_all(exec)
        .await?;
        Ok(rows.into_iter().collect())
    }

}
