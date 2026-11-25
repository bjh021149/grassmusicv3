use std::str::FromStr;
use std::sync::Arc;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous};
use sqlx::SqlitePool;
use tokio::sync::Mutex;

use crate::core::batch::runner::BatchRegistry;
use crate::core::dlna_server::server::DlnaServer;

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    /// DLNA server lifecycle. `None` when stopped, `Some(...)` when running.
    /// Wrapped in Mutex so start/stop commands serialize properly.
    pub dlna_server: Arc<Mutex<Option<DlnaServer>>>,
    /// Lots en cours. Point de rendez-vous entre la commande qui lance un
    /// traitement de masse et celle qui l'annule — elles arrivent par deux
    /// appels séparés.
    pub batch: Arc<BatchRegistry>,
}

impl AppState {
    pub async fn new(database_url: &str) -> Result<Self, sqlx::Error> {
        // ═══════════════════════════════════════════════════════════════
        // PRAGMAS SQLite — Configuration performance
        // ═══════════════════════════════════════════════════════════════
        //
        // Ces commandes configurent le moteur SQLite pour une app desktop.
        // Elles s'appliquent à chaque connexion que le pool ouvre.
        //
        // WAL (Write-Ahead Logging) :
        //   - Les écritures vont dans un fichier .wal séparé
        //   - Les lectures continuent sur l'ancienne version pendant l'écriture
        //   - Résultat : lectures et écritures sont CONCURRENTES
        //   - L'UI ne freeze plus pendant un import massif
        //
        // synchronous = NORMAL :
        //   - Par défaut SQLite fait un fsync() à chaque COMMIT (mode FULL)
        //   - En NORMAL, fsync seulement aux checkpoints WAL
        //   - Si crash pendant un COMMIT : on perd 1 transaction mais la DB reste cohérente
        //   - Bon compromis perf/sécurité pour une app desktop
        //
        // cache_size = -64000 (64 MB) :
        //   - Le cache par défaut est 2 MB (2000 pages)
        //   - On le monte à 64 MB pour garder plus de données en RAM
        //   - Les requêtes répétées ne relisent pas le disque
        //   - Valeur négative = en kilobytes
        //
        // temp_store = MEMORY :
        //   - Les tables temporaires (ORDER BY, GROUP BY) vont en RAM
        //   - Au lieu de fichiers temporaires sur disque
        //   - Plus rapide pour les tris et agrégations
        //
        // Posés dans les options de connexion, ils valent pour CHAQUE connexion
        // du pool. Exécutés une fois sur le pool, seul `journal_mode` (enregistré
        // dans le fichier) s'appliquait partout ; les trois autres ne touchaient
        // que la connexion qui les avait reçus.
        let options = SqliteConnectOptions::from_str(database_url)?
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .pragma("cache_size", "-64000")
            .pragma("temp_store", "MEMORY");
        let pool: sqlx::Pool<sqlx::Sqlite> = SqlitePool::connect_with(options).await?;

        log::debug!("SQLite PRAGMAs configured (WAL + NORMAL + 64MB cache)");

        // ═══════════════════════════════════════════════════════════════
        // Migrations — Création/mise à jour du schéma
        // ═══════════════════════════════════════════════════════════════
        // L'erreur remonte, elle ne tue pas le processus. Un `expect` ici est
        // invisible : une application graphique n'a pas de console sous
        // Windows, le panic part dans le vide, et l'utilisateur voit une
        // application qui « ne se lance pas » sans un mot d'explication.
        backup_before_migration(&pool, database_url).await;

        sqlx::migrate!("./SQL/").run(&pool).await?;

        log::info!("✅ Database migrations completed successfully / 数据库迁移成功！");

        // ═══════════════════════════════════════════════════════════════
        // INDEX — Accélérer les requêtes fréquentes
        // ═══════════════════════════════════════════════════════════════
        //
        // Sans index, SQLite fait un "full table scan" : il lit CHAQUE
        // ligne de la table pour trouver celles qui matchent le WHERE.
        // Avec 8000+ tracks, c'est lent.
        //
        // Un index est comme l'index d'un livre : au lieu de lire
        // toutes les pages, on va directement à la bonne page.
        //
        // CREATE INDEX IF NOT EXISTS → ne recrée pas l'index s'il existe
        //
        // Convention de nommage : idx_{table}_{colonne(s)}
        //
        // On indexe les colonnes utilisées dans les clauses WHERE et JOIN
        // les plus fréquentes :

        let indexes = [
            // library_tracks : la table la plus requêtée
            // WHERE library_id = ? → utilisé dans TOUTES les pages
            "CREATE INDEX IF NOT EXISTS idx_lt_library_id ON library_tracks(library_id)",
            // WHERE file_id = ? → utilisé pour le skip unchanged à l'import
            "CREATE INDEX IF NOT EXISTS idx_lt_file_id ON library_tracks(file_id)",
            // WHERE cache_id = ? → JOIN avec library_cache
            "CREATE INDEX IF NOT EXISTS idx_lt_cache_id ON library_tracks(cache_id)",
            // WHERE library_id + ORDER BY play_count → page stats top écoutés
            "CREATE INDEX IF NOT EXISTS idx_lt_play_count ON library_tracks(library_id, play_count DESC)",

            // library_albums : WHERE library_id = ?
            "CREATE INDEX IF NOT EXISTS idx_la_library_id ON library_albums(library_id)",
            // library_albums : WHERE artist_id = ? → page artiste (albums de l'artiste)
            "CREATE INDEX IF NOT EXISTS idx_la_artist_id ON library_albums(artist_id)",
            // library_albums : genre lookup → artistes similaires
            "CREATE INDEX IF NOT EXISTS idx_la_genre ON library_albums(library_id, genre)",
            // Compatibilité descendante. Une version antérieure à la 0.2.5 vise
            // `ON CONFLICT(library_id, artist_id, title_normalized)`, que la
            // migration a supprimé : sans cet index elle ne peut plus indexer
            // un seul fichier. Il échoue sans bruit si des doublons existent.
            crate::repository::library::library_album_repository::INDEX_COMPAT_0_2_4,

            // library_tracks : WHERE artist_id = ? → page artiste (tracks)
            "CREATE INDEX IF NOT EXISTS idx_lt_artist_id ON library_tracks(artist_id)",
            // Compter les pistes d'un artiste dans une bibliothèque : sans cet
            // index le planificateur retombait sur `library_id` seul, des
            // milliers de lignes balayées par artiste.
            "CREATE INDEX IF NOT EXISTS idx_lt_library_artist ON library_tracks(library_id, artist_id)",
            // library_tracks : WHERE library_album_id = ? → page album
            "CREATE INDEX IF NOT EXISTS idx_lt_album_id ON library_tracks(library_album_id)",

            // library_artists : WHERE library_id = ?
            "CREATE INDEX IF NOT EXISTS idx_lart_library_id ON library_artists(library_id)",
            // library_artists : WHERE artist_id = ? → recherche, page artiste
            "CREATE INDEX IF NOT EXISTS idx_lart_artist_id ON library_artists(artist_id)",

            // library_track_artists : la table de liaison artiste ↔ track
            // C'est une table N:N, les JOINs dessus sont fréquents
            "CREATE INDEX IF NOT EXISTS idx_lta_library_track ON library_track_artists(library_track_id)",
            "CREATE INDEX IF NOT EXISTS idx_lta_artist ON library_track_artists(artist_id)",
            "CREATE INDEX IF NOT EXISTS idx_lta_library ON library_track_artists(library_id)",

            // library_files : WHERE path = ? → vérification d'existence à l'import
            "CREATE INDEX IF NOT EXISTS idx_lf_path ON library_files(path)",

            // library_cache : WHERE genre → page genres
            "CREATE INDEX IF NOT EXISTS idx_lc_genre ON library_cache(genre)",
        ];

        for idx in &indexes {
            if let Err(e) = sqlx::query(*idx).execute(&pool).await {
                log::warn!("Index creation warning: {}", e);
            }
        }

        log::debug!("SQLite indexes created/verified / SQLite 索引创建并验证完成");

        // Après les index, et non avant : il recompte les pistes de chaque
        // artiste, ce qui sans `idx_lt_library_artist` prenait 2,7 s.
        //
        // La migration laisse `album_dir` vide ; sans ce passage l'indexation
        // ne retrouverait plus les albums déjà en base. Idempotent et muet
        // quand il n'y a rien à faire.
        if let Err(e) = crate::service::library::album_merge::consolidate(&pool).await {
            log::error!("⚠️ Album consolidation / 专辑合并整理: {e}");
        }

        if let Err(e) = deduplicate_album_tracks(&pool).await {
            log::warn!("⚠️ Album track deduplication warning: {e}");
        }

        if let Err(e) = cleanup_duplicate_liked_tracks(&pool).await {
            log::warn!("⚠️ Liked track deduplication warning: {e}");
        }

        Ok(Self {
            pool,
            dlna_server: Arc::new(Mutex::new(None)),
            batch: Arc::new(BatchRegistry::default()),
        })
    }
}

/// 同一专辑中跨来源（如本地 + OpenList）重复添加的音轨去重，保留单条 track 并把所有来源统一登记为 version
async fn deduplicate_album_tracks(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    #[derive(sqlx::FromRow)]
    struct DupPair {
        dup_id: String,
        dup_path: String,
        keep_id: String,
        keep_path: String,
    }

    let pairs: Vec<DupPair> = sqlx::query_as::<_, DupPair>(
        r#"
        SELECT lt1.id AS dup_id, lf1.path AS dup_path,
               lt2.id AS keep_id, lf2.path AS keep_path
        FROM library_tracks lt1
        JOIN library_files lf1 ON lf1.id = lt1.file_id
        JOIN library_tracks lt2 ON lt1.library_album_id = lt2.library_album_id AND lt1.id <> lt2.id AND lt1.rowid > lt2.rowid
        JOIN library_files lf2 ON lf2.id = lt2.file_id
        WHERE (
            (lt1.track_number IS NOT NULL AND lt1.disc_number = lt2.disc_number AND lt1.track_number = lt2.track_number)
            OR lt1.title_normalized = lt2.title_normalized
        )
        "#
    )
    .fetch_all(pool)
    .await?;

    if pairs.is_empty() {
        return Ok(());
    }

    log::info!("正在整理专辑中重复音轨，生成 version 记录: 发现 {} 组重复", pairs.len());

    for p in pairs {
        let _ = crate::service::media::catalog_service::ensure_for_path(pool, &p.dup_path).await;
        let _ = crate::service::media::catalog_service::ensure_for_path(pool, &p.keep_path).await;

        let keep_is_remote = crate::core::remote::is_openlist(&p.keep_path) || crate::core::remote::is_netease(&p.keep_path);
        let dup_is_local = !crate::core::remote::is_openlist(&p.dup_path) && !crate::core::remote::is_netease(&p.dup_path);

        if keep_is_remote && dup_is_local {
            let file_id: Option<String> = sqlx::query_scalar("SELECT id FROM library_files WHERE path = ?")
                .bind(&p.dup_path)
                .fetch_optional(pool)
                .await?;
            let cache_id: Option<i64> = sqlx::query_scalar("SELECT id FROM library_cache WHERE path = ?")
                .bind(&p.dup_path)
                .fetch_optional(pool)
                .await?;
            if let (Some(fid), Some(cid)) = (file_id, cache_id) {
                let _ = sqlx::query("UPDATE library_tracks SET file_id = ?, cache_id = ? WHERE id = ?")
                    .bind(fid)
                    .bind(cid)
                    .bind(&p.keep_id)
                    .execute(pool)
                    .await;
            }
        }

        let _ = sqlx::query("DELETE FROM library_tracks WHERE id = ?")
            .bind(&p.dup_id)
            .execute(pool)
            .await;
    }

    let _ = sqlx::query(
        r#"
        UPDATE library_albums
        SET total_tracks = (
            SELECT COUNT(*) FROM library_tracks WHERE library_tracks.library_album_id = library_albums.id
        )
        "#
    )
    .execute(pool)
    .await;

    Ok(())
}

/// 清理 track_liked 表中因同步或多来源产生的重复收藏条目（例如同一首歌既有 netease:// 又有 openlist://）
async fn cleanup_duplicate_liked_tracks(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    // 1. 基于 version 表的 media_id 关联清理：如果同一首歌已经有其它记录（如 netease://）在 track_liked 里，删除 openlist:// 重复行
    let done = sqlx::query(
        r#"
        DELETE FROM track_liked
        WHERE path LIKE 'openlist://%'
          AND EXISTS (
            SELECT 1 FROM version v_open
            JOIN version v_alt ON v_open.media_id = v_alt.media_id
            JOIN track_liked tl2 ON tl2.path = v_alt.uri AND tl2.profil_id = track_liked.profil_id
            WHERE v_open.uri = track_liked.path AND tl2.path != track_liked.path
          )
        "#
    )
    .execute(pool)
    .await;
    if let Ok(res) = done {
        if res.rows_affected() > 0 {
            log::info!("[cleanup_liked] 基于 version 关联删除了 {} 条重复的 openlist 红心记录", res.rows_affected());
        }
    }

    // 2. 兜底清理：针对没有 library_cache 的 openlist 孤立重复项，通过歌名/路径比对
    let openlist_rows: Vec<(i64, i64, String)> = match sqlx::query_as::<_, (i64, i64, String)>(
        "SELECT id, profil_id, path FROM track_liked WHERE path LIKE 'openlist://%' AND library_cache_id IS NULL"
    )
    .fetch_all(pool)
    .await {
        Ok(r) => r,
        Err(_) => Vec::new(),
    };

    for (row_id, pid, op_path) in openlist_rows {
        let filename = op_path.rsplit('/').next().unwrap_or(&op_path);
        let title = filename.rsplit('.').next().map(|ext| &filename[..filename.len().saturating_sub(ext.len() + 1)]).unwrap_or(filename);
        if title.is_empty() { continue; }

        let has_match: bool = sqlx::query_scalar::<_, i64>(
            r#"
            SELECT 1 FROM track_liked tl
            LEFT JOIN library_cache lc ON lc.id = tl.library_cache_id
            WHERE tl.profil_id = ? AND tl.id != ?
              AND (
                lc.title = ?
                OR tl.path LIKE '%' || ? || '%'
              )
            LIMIT 1
            "#
        )
        .bind(pid)
        .bind(row_id)
        .bind(title)
        .bind(title)
        .fetch_optional(pool)
        .await
        .unwrap_or(None)
        .is_some();

        if has_match {
            log::info!("[cleanup_liked] 移除重复的 openlist 红心记录 id={}, path={}", row_id, op_path);
            let _ = sqlx::query("DELETE FROM track_liked WHERE id = ?").bind(row_id).execute(pool).await;
        }
    }

    Ok(())
}

/// Le fichier de base derrière une URL `sqlite:...?mode=rwc`.
fn base_path(url: &str) -> Option<String> {
    let sans_schema = url.strip_prefix("sqlite:")?;
    let chemin = sans_schema.split('?').next()?;
    if chemin.is_empty() || chemin == ":memory:" {
        return None;
    }
    Some(chemin.to_string())
}

/// Une copie de la base avant d'appliquer une migration en attente.
///
/// Celles qui reconstruisent une table touchent au cœur de la bibliothèque, et
/// une transaction annulée ne protège pas d'un disque plein ou d'un schéma qui
/// a dérivé. `VACUUM INTO` prend un instantané cohérent, WAL compris, là où une
/// copie de fichier laisserait le journal de côté.
async fn backup_before_migration(pool: &SqlitePool, database_url: &str) {
    let attendue = sqlx::migrate!("./SQL/")
        .migrations
        .last()
        .map(|m| m.version)
        .unwrap_or(0);

    // Table absente : installation neuve, il n'y a rien à perdre.
    let appliquee = match sqlx::query_scalar::<_, Option<i64>>(
        "SELECT MAX(version) FROM _sqlx_migrations",
    )
    .fetch_one(pool)
    .await
    {
        Ok(Some(v)) => v,
        _ => return,
    };

    if appliquee >= attendue {
        return;
    }

    let Some(chemin) = base_path(database_url) else {
        return;
    };

    // Une seule sauvegarde à la fois : 83 Mo par copie sur une vraie
    // bibliothèque, et seule la plus récente sert à quelque chose.
    if let Some(dossier) = std::path::Path::new(&chemin).parent() {
        if let Ok(entrees) = std::fs::read_dir(dossier) {
            for entree in entrees.flatten() {
                let nom = entree.file_name().to_string_lossy().to_string();
                if nom.contains(".avant-") && nom.ends_with(".bak") {
                    let _ = std::fs::remove_file(entree.path());
                }
            }
        }
    }

    let copie = format!("{chemin}.avant-{appliquee}.bak");
    let _ = std::fs::remove_file(&copie);

    // `VACUUM INTO` n'accepte pas de paramètre lié ; le chemin vient de notre
    // propre dossier de données, pas de l'utilisateur.
    let echappe = copie.replace('\'', "''");
    match sqlx::query(sqlx::AssertSqlSafe(format!("VACUUM INTO '{echappe}'")))
        .execute(pool)
        .await
    {
        Ok(_) => log::info!("💾 Database backed up before migration: {copie} / 迁移前数据库已备份: {copie}"),
        Err(e) => log::error!(
            "⚠️ Database backup failed before migration ({e}) — continuing... / 迁移前备份数据库失败 ({e}) — 继续进行"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_url_gives_the_file() {
        assert_eq!(
            base_path(r"sqlite:C:\Users\d\AppData\grassmusic.db?mode=rwc").as_deref(),
            Some(r"C:\Users\d\AppData\grassmusic.db")
        );
        assert_eq!(base_path("sqlite:/home/d/m.db").as_deref(), Some("/home/d/m.db"));
        assert_eq!(base_path("sqlite::memory:"), None);
        assert_eq!(base_path("postgres://x"), None);
    }

    #[tokio::test]
    async fn an_outdated_database_is_backed_up() {
        let dossier = std::env::temp_dir().join(format!("rm-sauv-{}", std::process::id()));
        std::fs::create_dir_all(&dossier).expect("dossier");
        let chemin = dossier.join("essai.db");
        let _ = std::fs::remove_file(&chemin);
        let url = format!("sqlite:{}?mode=rwc", chemin.display());

        let pool = SqlitePool::connect(&url).await.expect("base");
        sqlx::query("CREATE TABLE _sqlx_migrations (version BIGINT PRIMARY KEY)")
            .execute(&pool).await.expect("table");
        sqlx::query("INSERT INTO _sqlx_migrations VALUES (1)")
            .execute(&pool).await.expect("version en retard");

        backup_before_migration(&pool, &url).await;
        let copie = format!("{}.avant-1.bak", chemin.display());
        assert!(std::path::Path::new(&copie).exists(), "sauvegarde attendue en {copie}");

        // À jour : plus de sauvegarde.
        let derniere = sqlx::migrate!("./SQL/").migrations.last().map(|m| m.version).unwrap_or(0);
        sqlx::query("UPDATE _sqlx_migrations SET version = ?").bind(derniere)
            .execute(&pool).await.expect("mise à jour");
        std::fs::remove_file(&copie).expect("retrait");
        backup_before_migration(&pool, &url).await;
        assert!(!std::path::Path::new(&copie).exists(), "aucune sauvegarde attendue");

        pool.close().await;
        let _ = std::fs::remove_dir_all(&dossier);
    }

    #[tokio::test]
    async fn every_connection_gets_pragmas() {
        let dossier = std::env::temp_dir().join(format!("rm-pragmas-{}", std::process::id()));
        std::fs::create_dir_all(&dossier).expect("dossier");
        let url = format!("sqlite:{}?mode=rwc", dossier.join("essai.db").display());
        let etat = AppState::new(&url).await.expect("base");

        // Tenues en même temps : le pool ne peut pas resservir la même.
        let mut connexions = Vec::new();
        for _ in 0..3 {
            connexions.push(etat.pool.acquire().await.expect("connexion"));
        }
        for c in connexions.iter_mut() {
            let synchronous: i64 = sqlx::query_scalar("PRAGMA synchronous").fetch_one(&mut **c).await.expect("synchronous");
            let temp_store: i64 = sqlx::query_scalar("PRAGMA temp_store").fetch_one(&mut **c).await.expect("temp_store");
            let cache_size: i64 = sqlx::query_scalar("PRAGMA cache_size").fetch_one(&mut **c).await.expect("cache_size");
            assert_eq!((synchronous, temp_store, cache_size), (1, 2, -64000), "NORMAL, MEMORY, 64 Mo");
        }

        drop(connexions);
        etat.pool.close().await;
        let _ = std::fs::remove_dir_all(&dossier);
    }
}
