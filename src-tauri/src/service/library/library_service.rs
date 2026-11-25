use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};
use chrono::Utc;
use rayon::prelude::*;
use serde::Serialize;
use sqlx::{SqlitePool, SqliteConnection};
use tauri::{Manager, Emitter};
use tauri::path::BaseDirectory;

use crate::entity::artist::artist::{Artist, ArtistCreate};
use crate::entity::library::library_album::{LibraryAlbum, LibraryAlbumCreate};
use crate::entity::library::library_album_artist::{LibraryAlbumArtistCreate};
use crate::entity::library::library_artist::{LibraryArtist, LibraryArtistCreate};
use crate::entity::library::library_cache::{LibraryCache, LibraryCacheCreate};
use crate::entity::library::library_dirs::{LibraryDir, LibraryDirCreate};
use crate::entity::library::library_track::{LibraryTrack, LibraryTrackCreate};
use crate::entity::library::library_track_artist::LibraryTrackArtistCreate;
use crate::helper::files::reader::read_dir_deep_with_progress;
use crate::helper::task::{Task, TaskToken};
use crate::helper::library::thumbnail_helper::{migrate_old_thumbnails, thumbnail_saver};
use crate::helper::string::string::{normalize_name, normalize_sort_name, split_artists};
use crate::mapper::library::track::mapper_track::to_track_list_view;
use crate::repository::artist::artist_repository::ArtistRepository;
use crate::repository::library::library_album_artist_repository::LibraryAlbumArtistRepository;
use crate::repository::library::library_album_repository::LibraryAlbumRepository;
use crate::repository::library::library_artist_repository::LibraryArtistRepository;
use crate::repository::library::library_cache_repository::LibraryCacheRepository;
use crate::repository::library::library_dirs_repository::LibraryDirRepository;
use crate::repository::library::library_files_repository::LibraryFilesRepository;
use crate::repository::library::library_track_artist_repository::LibraryTrackArtistRepository;
use crate::repository::library::library_track_repository::LibraryTrackRepository;
use crate::{core::audio_analyser::audio_analyser::AudioAnalyser, entity::audio::audio_file::AudioFile};
use crate::entity::audio::audio_tags::AudioTags;
use crate::entity::library::library_files::{LibraryFile, LibraryFileCreate};
use crate::mapper::library::track::track_list_item_view::TrackListView;
use crate::service::library::album_folder::album_root;
use crate::service::library::artist_split;

// ============================================================================
// RÉSULTAT D'ANALYSE D'UN FICHIER (phase CPU, sync, rayon-compatible)
// ============================================================================
// Cette struct transporte les données entre la phase d'analyse (parallèle)
// et la phase d'écriture DB (séquentielle dans la transaction).

pub struct FileAnalysisResult {
    pub path: String,
    pub filename: String,
    pub extension: String,
    pub size: i64,
    pub file_modified: Option<String>,
    pub audio_file: AudioFile,
    pub thumbnail_url: Option<String>,
}

/// Pochettes de dossier (cover.jpg…) d'un import, cherchées une fois par dossier :
/// avant, chaque morceau testait 25 noms puis relisait l'image. Un seul fil la
/// cherche, les autres morceaux du dossier attendent son résultat.
#[derive(Default)]
struct FolderCovers(Mutex<HashMap<PathBuf, Arc<OnceLock<Option<String>>>>>);

impl FolderCovers {
    fn thumbnail(&self, folder: &Path, covers_dir: &PathBuf) -> Option<String> {
        let cellule = self.0.lock().ok()?.entry(folder.to_path_buf()).or_default().clone();
        cellule
            .get_or_init(|| {
                let chemin = AudioAnalyser::find_folder_cover(folder)?;
                let image = AudioAnalyser::read_cover_file(&chemin).ok()?;
                if image.image_data.is_empty() {
                    return None;
                }
                thumbnail_saver(covers_dir, &image.image_data, false).ok()
            })
            .clone()
    }
}

/// Date de modification d'un fichier, en secondes, telle qu'enregistrée en base.
pub(crate) fn modified_secs(metadata: &std::fs::Metadata) -> Option<String> {
    metadata.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs().to_string())
}

#[derive(Clone, Debug, Default)]
pub struct OpenlistTrack {
    pub track_number: usize,
    pub title: String,
    pub artist: String,
    pub start: f64,
    pub end: Option<f64>,
}

impl OpenlistTrack {
    pub fn duration(&self) -> f64 {
        self.end.map(|e| (e - self.start).max(0.0)).unwrap_or(0.0)
    }
}

#[derive(Clone, Debug, Default)]
pub struct OpenlistCdDisc {
    pub audio_uri: String,
    pub extension: String,
    pub album: String,
    pub artist: String,
    pub year: Option<String>,
    pub genre: Option<String>,
    pub size: i64,
    pub modified: Option<String>,
    pub thumbnail_url: Option<String>,
    pub tracks: Vec<OpenlistTrack>,
}

#[derive(Clone, Debug, Default)]
pub struct OpenlistFileInfo {
    pub size: i64,
    pub modified: Option<String>,
    pub thumbnail_url: Option<String>,
}

static OPENLIST_CD_CACHE: OnceLock<RwLock<HashMap<String, OpenlistCdDisc>>> = OnceLock::new();
static OPENLIST_FILE_CACHE: OnceLock<RwLock<HashMap<String, OpenlistFileInfo>>> = OnceLock::new();

fn openlist_cd_cache() -> &'static RwLock<HashMap<String, OpenlistCdDisc>> {
    OPENLIST_CD_CACHE.get_or_init(Default::default)
}

fn openlist_file_cache() -> &'static RwLock<HashMap<String, OpenlistFileInfo>> {
    OPENLIST_FILE_CACHE.get_or_init(Default::default)
}

fn parse_openlist_filename(filename: &str) -> (Option<String>, String, Option<u16>) {
    let mut parts: Vec<&str> = filename.split('.').collect();
    if parts.len() > 1 {
        parts.pop();
    }
    let stem = parts.join(".");
    let mut rest = stem.trim();
    let mut track_no = None;

    if let Some(pos) = rest.find(|c: char| !c.is_ascii_digit()) {
        if pos > 0 && pos <= 3 {
            if let Ok(n) = rest[..pos].parse::<u16>() {
                let sep = &rest[pos..];
                if sep.starts_with(". ") || sep.starts_with(" - ") || sep.starts_with(' ') || sep.starts_with('.') {
                    track_no = Some(n);
                    rest = sep.trim_start_matches(|c: char| c == '.' || c == '-' || c.is_whitespace()).trim();
                }
            }
        }
    }

    if let Some((art, tit)) = rest.split_once(" - ") {
        (Some(art.trim().to_string()), tit.trim().to_string(), track_no)
    } else {
        (None, rest.to_string(), track_no)
    }
}

fn analyse_openlist_file(file_str: &str, _covers_dir: &PathBuf) -> Result<FileAnalysisResult, String> {
    let (real_file, subtrack) = crate::helper::fpl::parse_subtrack_path(file_str);
    let real_str = real_file.to_string_lossy().to_string();

    if let Some(st) = subtrack {
        let disc = openlist_cd_cache().read().ok().and_then(|c| c.get(&real_str).cloned())
            .ok_or_else(|| format!("OpenList CD disc not found in cache for {}", real_str))?;

        let cd_track = disc.tracks.iter().find(|t| t.track_number == st.track_number)
            .ok_or_else(|| format!("Subtrack #{} not found in CD", st.track_number))?;

        let duration = cd_track.duration();
        let filename = format!("{:02}. {}.{}", cd_track.track_number, cd_track.title, disc.extension);

        let mut tags = AudioTags::new();
        tags.title = Some(cd_track.title.clone());
        tags.artist = Some(cd_track.artist.clone());
        tags.album = Some(disc.album.clone());
        tags.album_artist = if disc.artist.is_empty() { None } else { Some(disc.artist.clone()) };
        tags.track_number = Some(cd_track.track_number as u16);
        tags.disc_number = Some(1);
        tags.year = disc.year.clone();
        tags.genre = disc.genre.clone();

        let mut audio_file = AudioFile::default();
        audio_file.path = file_str.to_string();
        audio_file.duration = duration as f32;
        audio_file.file_size = disc.size.max(0) as u64;
        audio_file.audio_format = crate::service::external_server::sync_service::audio_format(Some(&disc.extension));
        audio_file.tags = tags;

        return Ok(FileAnalysisResult {
            path: file_str.to_string(),
            filename,
            extension: disc.extension.clone(),
            size: disc.size,
            file_modified: disc.modified.clone(),
            audio_file,
            thumbnail_url: disc.thumbnail_url.clone(),
        });
    }

    let meta = openlist_file_cache().read().ok().and_then(|c| c.get(&real_str).cloned())
        .unwrap_or_default();

    let ext = std::path::Path::new(&real_str).extension()
        .and_then(|e| e.to_str()).unwrap_or("mp3").to_lowercase();
    let raw_name = std::path::Path::new(&real_str).file_name()
        .and_then(|n| n.to_str()).unwrap_or("track").to_string();

    let (artist, title, track_no) = parse_openlist_filename(&raw_name);

    let mut tags = AudioTags::new();
    tags.title = Some(title.clone());
    if let Some(art) = artist {
        tags.artist = Some(art);
    }
    tags.track_number = track_no;

    let mut audio_file = AudioFile::default();
    audio_file.path = file_str.to_string();
    audio_file.duration = 0.0;
    audio_file.audio_format = crate::service::external_server::sync_service::audio_format(Some(&ext));
    audio_file.file_size = meta.size.max(0) as u64;
    audio_file.tags = tags;

    Ok(FileAnalysisResult {
        path: file_str.to_string(),
        filename: raw_name,
        extension: ext,
        size: meta.size,
        file_modified: meta.modified,
        audio_file,
        thumbnail_url: meta.thumbnail_url,
    })
}

/// Sort de la phase d'analyse d'un fichier.
enum Etape {
    /// Déjà indexé et inchangé sur le disque : repris de la base (id du fichier).
    Inchange(String),
    Analyse(Result<FileAnalysisResult, String>),
}

/// Un fichier indexé dont la date n'a pas bougé n'est pas relu : le rescan d'une
/// grande bibliothèque ne coûte plus qu'une date par fichier.
fn analyse_or_reuse(
    file: &PathBuf,
    indexes: &HashMap<String, (String, Option<String>)>,
    covers_dir: &PathBuf,
    covers: &FolderCovers,
) -> Etape {
    let file_str = file.to_string_lossy();
    let (real_path, _) = crate::helper::fpl::parse_subtrack_path(&file_str);
    if let Some((id, Some(en_base))) = indexes.get(file_str.as_ref()) {
        if crate::core::remote::is_openlist(&file_str) {
            let real_str = real_path.to_string_lossy();
            let cd_mod = openlist_cd_cache().read().ok().and_then(|c| c.get(real_str.as_ref()).and_then(|d| d.modified.clone()));
            let file_mod = openlist_file_cache().read().ok().and_then(|c| c.get(real_str.as_ref()).and_then(|f| f.modified.clone()));
            if let Some(m) = cd_mod.or(file_mod) {
                if en_base == &m {
                    return Etape::Inchange(id.clone());
                }
            }
        } else {
            let sur_disque = std::fs::metadata(&real_path).ok().as_ref().and_then(modified_secs);
            if sur_disque.as_ref() == Some(en_base) {
                return Etape::Inchange(id.clone());
            }
        }
    }
    Etape::Analyse(analyse_file_sync(file, covers_dir, covers))
}

// Analyse un fichier audio de manière synchrone (compatible rayon)
// Cette fonction fait le travail CPU : lire les métadonnées du FS,
// parser le fichier avec symphonia, extraire la cover
fn analyse_file_sync(file: &PathBuf, covers_dir: &PathBuf, covers: &FolderCovers) -> Result<FileAnalysisResult, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        analyse_file_inner(file, covers_dir, covers)
    }))
    .unwrap_or_else(|_| {
        let path = file.to_str().unwrap_or("?");
        log::error!("⛔ PANIC attrapé lors de l'analyse de : {}", path);
        Err(format!("Panic during analysis of {}", path))
    })
}

fn analyse_file_inner(file: &PathBuf, covers_dir: &PathBuf, covers: &FolderCovers) -> Result<FileAnalysisResult, String> {
    let file_str = file.to_str().ok_or("Invalid UTF-8 path")?.to_string();
    if crate::core::remote::is_openlist(&file_str) {
        return analyse_openlist_file(&file_str, covers_dir);
    }
    let (real_file, subtrack) = crate::helper::fpl::parse_subtrack_path(&file_str);

    if let Some(st) = subtrack {
        let metadata = std::fs::metadata(&real_file).map_err(|e| format!("metadata: {}", e))?;
        let size = metadata.len() as i64;
        let file_modified = modified_secs(&metadata);

        let base_audio = AudioAnalyser::analyse_for_import(&real_file).map_err(|e| e.to_string())?;

        let dir = real_file.parent().ok_or("No parent dir for CD")?;
        let cd = crate::helper::fpl::discover_cd(dir).ok_or("Failed to discover CD")?;

        let cd_track = cd.tracks.iter().find(|t| t.track_number == st.track_number)
            .ok_or_else(|| format!("Subtrack #{} not found in CD", st.track_number))?;

        let duration = cd_track.duration();

        let thumbnail_url = if let Some(ref cover_path) = cd.cover {
            if let Ok(cover_bytes) = std::fs::read(cover_path) {
                thumbnail_saver(covers_dir, &cover_bytes, false).ok()
            } else {
                None
            }
        } else {
            match base_audio.tags.attached_images.first() {
                Some(img) if !img.image_data.is_empty() => thumbnail_saver(covers_dir, &img.image_data, false).ok(),
                _ => covers.thumbnail(dir, covers_dir),
            }
        };

        let ext_str = real_file.extension().and_then(|e| e.to_str()).unwrap_or("flac");
        let filename = format!("{:02}. {}.{}", cd_track.track_number, cd_track.title, ext_str);
        let extension = ext_str.to_lowercase();

        let mut tags = base_audio.tags.clone();
        tags.title = Some(cd_track.title.clone());
        tags.artist = Some(cd_track.artist.clone());
        tags.album = Some(cd_track.album.clone());
        tags.album_artist = if cd.artist.is_empty() { None } else { Some(cd.artist.clone()) };
        tags.track_number = Some(cd_track.track_number as u16);
        tags.disc_number = Some(1);
        if let Some(ref y) = cd.year {
            tags.year = Some(y.clone());
        }
        if let Some(ref g) = cd.genre {
            tags.genre = Some(g.clone());
        }

        let mut audio_file = base_audio;
        audio_file.path = file_str.clone();
        audio_file.duration = duration as f32;
        audio_file.tags = tags;

        return Ok(FileAnalysisResult {
            path: file_str,
            filename,
            extension,
            size,
            file_modified,
            audio_file,
            thumbnail_url,
        });
    }

    let path = file_str;
    let filename = file.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
    let extension = file.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).unwrap_or_default();

    let metadata = std::fs::metadata(&path).map_err(|e| format!("metadata: {}", e))?;
    let size = metadata.len() as i64;
    let file_modified = modified_secs(&metadata);

    let audio_file = AudioAnalyser::analyse_for_import(file).map_err(|e| e.to_string())?;

    // Pochette intégrée d'abord ; à défaut, celle du dossier, partagée par ses morceaux.
    let thumbnail_url = match audio_file.tags.attached_images.first() {
        Some(img) if img.image_data.is_empty() => None,
        Some(img) => thumbnail_saver(covers_dir, &img.image_data, false).ok(),
        None => file.parent().and_then(|dossier| covers.thumbnail(dossier, covers_dir)),
    };

    Ok(FileAnalysisResult { path, filename, extension, size, file_modified, audio_file, thumbnail_url })
}

pub struct LibrarySaveContext {
    pub pool: SqlitePool,
    pub covers_dir: PathBuf,
}

pub fn create_context(
    app: tauri::AppHandle,
    pool_api: &SqlitePool
) -> LibrarySaveContext {
    let covers_dir: PathBuf = app
        .path()
        .resolve("covers", BaseDirectory::AppData)
        .unwrap_or_else(|_| PathBuf::from("covers"));

    LibrarySaveContext {
        pool: pool_api.clone(),
        covers_dir,
    }
}

// ============================================================================
// EVENTS DE PROGRESSION
// ============================================================================

/// Import ou rescan : un seul à la fois, arrêtable.
pub static IMPORT: Task = Task::new();

#[derive(Clone, Serialize)]
pub struct ImportStart {
    pub library_id: i64,
    pub directory: String,
}

#[derive(Clone, Serialize)]
pub struct ImportListing {
    pub library_id: i64,
    pub directory: String,
    pub found: usize,
}

#[derive(Clone, Serialize)]
pub struct ImportProgress {
    pub library_id: i64,
    pub directory: String,
    pub current: usize,
    pub total: usize,
    pub percent: usize,
    pub file_name: String,
    /// Nouveaux morceaux, pas encore validés en base.
    pub added: usize,
}

#[derive(Clone, Serialize)]
pub struct ImportComplete {
    pub library_id: i64,
    pub directory: String,
    pub total: usize,
    pub cancelled: bool,
    pub duration_ms: u128,
    /// Number of files skipped because of an analysis or DB error.
    pub skipped: usize,
}

#[derive(Clone, Serialize)]
pub struct RescanProgressPayload {
    pub library_id: i64,
    pub current: usize,
    pub total: usize,
}

/// Progression d'un rescan, cumulée sur tous les dossiers de la bibliothèque.
pub struct RescanProgress {
    library_id: i64,
    current: usize,
    total: usize,
    derniere_emission: Option<Instant>,
}

impl RescanProgress {
    pub fn new(library_id: i64, total: usize) -> Self {
        Self { library_id, current: 0, total, derniere_emission: None }
    }

    /// Au plus un évènement toutes les 100 ms ; le premier et le dernier passent toujours.
    pub fn emit_progress(&mut self, app: &tauri::AppHandle) {
        let due = self.derniere_emission
            .map_or(true, |t| t.elapsed() >= std::time::Duration::from_millis(100));
        if !due && self.current < self.total {
            return;
        }
        self.derniere_emission = Some(Instant::now());
        let _ = app.emit("rescan-progress", RescanProgressPayload {
            library_id: self.library_id,
            current: self.current,
            total: self.total,
        });
    }

    fn advance(&mut self, app: &tauri::AppHandle) {
        self.current += 1;
        self.emit_progress(app);
    }
}

// ============================================================================
// IMPORT D'UN DOSSIER DANS LA BIBLIOTHÈQUE
// ============================================================================
//
// Fonctionnement :
// 1. On scanne le dossier récursivement pour lister tous les fichiers audio
// 2. Par lot de 8 fichiers : analyse d'abord, HORS transaction, puis une
//    transaction courte (BEGIN IMMEDIATE) pour écrire le lot
//    → Le verrou d'écriture ne dure que le temps d'écrire 8 fichiers
// 3. Pour chaque fichier, on émet un event Tauri "import-progress" au frontend
// 4. À la fin, on émet "import-complete"
//
// Pourquoi pas une seule transaction pour tout l'import ?
// - SQLite n'a qu'un écrivain à la fois, même en WAL
// - Une transaction englobant l'analyse (lecture des fichiers, parfois sur un
//   partage réseau) gardait le verrou plusieurs minutes : la file de lecture,
//   l'historique, les compteurs attendaient 5 s (busy_timeout) puis échouaient
//   en « database is locked »
//
// Pourquoi BEGIN IMMEDIATE ?
// - Le lot lit (fichier déjà connu ?) puis écrit : en BEGIN simple, si une
//   autre écriture passe entre les deux, SQLite refuse aussitôt, sans attendre
// - BEGIN IMMEDIATE prend le verrou d'écriture d'emblée et attend son tour
//
// ============================================================================

pub async fn save_dir_to_library(
    app: tauri::AppHandle,
    pool_api: &SqlitePool,
    library_id: i64,
    directory: String,
    jeton: &TaskToken,
) -> Result<Vec<TrackListView>, String> {

    // Enregistré avant le listage pour apparaître tout de suite.
    let library_dir = find_or_create_dir(pool_api, library_id, &directory).await?;
    let _ = app.emit("import-start", ImportStart { library_id, directory: directory.clone() });

    let Some(Listing { files, unreadable }) = list_files(&app, library_id, &directory).await else {
        let _ = LibraryDirRepository::update_scan_result(
            pool_api, &library_dir.id, 0, 0, "cancelled", None,
        ).await;
        let _ = app.emit("import-complete", ImportComplete {
            library_id, directory, total: 0, cancelled: true, duration_ms: 0, skipped: 0,
        });
        return Ok(Vec::new());
    };

    // Avant le scan : un fichier renommé ou déplacé garde sa piste au lieu d'en recréer une.
    if !crate::core::remote::is_openlist(&directory) {
        if let Err(e) = crate::service::library::missing_files::relink_renamed(pool_api, library_id, std::slice::from_ref(&directory), &files, &unreadable).await {
            log::warn!("📁 Renommages de {directory} non suivis : {e}");
        }
    }
    let listed = files.clone();
    let tracks = save_files_to_library(app, pool_api, library_id, directory.clone(), files, None, jeton).await?;
    // Listage complet et scan mené au bout : ce qui manque au disque quitte la bibliothèque.
    if !jeton.is_cancelled() {
        if let Err(e) = crate::service::library::missing_files::remove_missing_files(pool_api, library_id, &directory, &listed, &unreadable).await {
            log::warn!("📁 Fichiers disparus de {directory} non retirés : {e}");
        }
    }
    Ok(tracks)
}

/// Fichiers audio d'un dossier, et ses sous-dossiers illisibles (leurs fichiers manquent à `files`).
pub struct Listing {
    pub files: Vec<PathBuf>,
    pub unreadable: Vec<PathBuf>,
}

async fn list_openlist_files(
    app: &tauri::AppHandle,
    library_id: i64,
    directory: &str,
) -> Option<Listing> {
    let root_alist = crate::core::remote::openlist_to_alist_path(directory).unwrap_or_else(|| "/".to_string());
    let client = crate::musicapi::commands::alist_client();
    let covers_dir = app.path().resolve("covers", BaseDirectory::AppData).unwrap_or_else(|_| PathBuf::from("covers"));

    let mut queue = std::collections::VecDeque::new();
    queue.push_back(root_alist);

    let mut all_files: Vec<PathBuf> = Vec::new();
    let mut unreadable: Vec<PathBuf> = Vec::new();

    let audio_exts = [
        "flac", "wav", "mp3", "m4a", "aac", "ogg", "opus", "dsf", "dff", "ape", "alac", "aiff", "aif"
    ];

    while let Some(current_dir) = queue.pop_front() {
        if IMPORT.is_cancel_requested() {
            return None;
        }

        let content = match client.list_directory(&current_dir).await {
            Ok(v) => v,
            Err(e) => {
                log::warn!("OpenList 读取目录失败 ({current_dir}): {e}");
                unreadable.push(PathBuf::from(crate::core::remote::alist_to_openlist_uri(&current_dir)));
                continue;
            }
        };

        let items = content.as_array().cloned().unwrap_or_default();
        let mut cue_files: Vec<(String, i64, Option<String>)> = Vec::new();
        let mut fpl_files: Vec<(String, i64, Option<String>)> = Vec::new();
        let mut image_files: Vec<(String, i64, Option<String>)> = Vec::new();
        let mut audio_files: Vec<(String, i64, Option<String>)> = Vec::new();

        for item in items {
            let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if name.is_empty() {
                continue;
            }
            let is_dir = item.get("is_dir").and_then(|v| v.as_bool()).unwrap_or(false);
            let size = item.get("size").and_then(|v| v.as_i64()).unwrap_or(0);
            let modified = item.get("modified").and_then(|v| v.as_str()).map(|s| s.to_string());

            if is_dir {
                let sub = format!("{}/{}", current_dir.trim_end_matches('/'), name);
                queue.push_back(sub);
            } else {
                let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
                if ext == "cue" {
                    cue_files.push((name, size, modified));
                } else if ext == "fpl" {
                    fpl_files.push((name, size, modified));
                } else if ["jpg", "jpeg", "png", "webp"].contains(&ext.as_str()) {
                    image_files.push((name, size, modified));
                } else if audio_exts.contains(&ext.as_str()) {
                    audio_files.push((name, size, modified));
                }
            }
        }

        let best_image = image_files.iter().max_by_key(|(name, _, _)| {
            let n = name.to_lowercase();
            if ["封面", "front", "cover", "folder", "albumart"].iter().any(|k| n.contains(k)) {
                100
            } else if ["封底", "back"].iter().any(|k| n.contains(k)) {
                10
            } else {
                30
            }
        });

        if (!cue_files.is_empty() || !fpl_files.is_empty()) && !audio_files.is_empty() {
            log::info!("💿 OpenList 目录发现 CUE/FPL 整轨 CD 唱片: {}", current_dir);

            let mut thumbnail_url = None;
            if let Some((img_name, _, _)) = best_image {
                let img_path = format!("{}/{}", current_dir.trim_end_matches('/'), img_name);
                if let Ok(bytes) = client.fetch_file_bytes(&img_path).await {
                    thumbnail_url = thumbnail_saver(&covers_dir, &bytes, false).ok();
                }
            }

            let cue_doc = if let Some((cue_name, _, _)) = cue_files.first() {
                let cue_path = format!("{}/{}", current_dir.trim_end_matches('/'), cue_name);
                match client.fetch_file_bytes(&cue_path).await {
                    Ok(bytes) => Some(crate::helper::fpl::parse_cue(&bytes)),
                    Err(e) => {
                        log::warn!("OpenList 读取 CUE 失败 ({cue_path}): {e}");
                        None
                    }
                }
            } else {
                None
            };

            let fpl_tracks = if let Some((fpl_name, _, _)) = fpl_files.first() {
                let fpl_path = format!("{}/{}", current_dir.trim_end_matches('/'), fpl_name);
                match client.fetch_file_bytes(&fpl_path).await {
                    Ok(bytes) => {
                        let parsed = crate::helper::fpl::parse_fpl(&bytes);
                        if parsed.is_empty() { None } else { Some(parsed) }
                    }
                    Err(e) => {
                        log::warn!("OpenList 读取 FPL 失败 ({fpl_path}): {e}");
                        None
                    }
                }
            } else {
                None
            };

            let primary_audio = if let Some(ct) = cue_doc.as_ref().and_then(|c| c.tracks.first()) {
                audio_files.iter().find(|(a, _, _)| a == &ct.file)
                    .or_else(|| audio_files.iter().find(|(a, _, _)| a.split('.').next() == ct.file.split('.').next()))
                    .unwrap_or(&audio_files[0])
            } else if let Some(ref_file) = fpl_tracks.as_ref().and_then(|f| f.first()).and_then(|t| t.referenced_file()) {
                audio_files.iter().find(|(a, _, _)| a == ref_file)
                    .unwrap_or(&audio_files[0])
            } else {
                &audio_files[0]
            };

            let audio_alist_path = format!("{}/{}", current_dir.trim_end_matches('/'), primary_audio.0);
            let audio_uri = crate::core::remote::alist_to_openlist_uri(&audio_alist_path);
            let audio_ext = primary_audio.0.rsplit('.').next().unwrap_or("flac").to_string();

            let mut album_title = String::new();
            let mut album_artist = String::new();
            let mut year = None;
            let mut genre = None;
            let mut tracks: Vec<OpenlistTrack> = Vec::new();

            if let Some(doc) = &cue_doc {
                album_title = doc.album.clone();
                album_artist = doc.performer.clone();
                year = doc.year.clone();
                genre = doc.genre.clone();

                for (i, ct) in doc.tracks.iter().enumerate() {
                    let title = ct.title.clone();
                    let artist = if ct.performer.is_empty() { album_artist.clone() } else { ct.performer.clone() };
                    let track_number = if ct.number > 0 { ct.number } else { i + 1 };
                    tracks.push(OpenlistTrack {
                        track_number,
                        title,
                        artist,
                        start: ct.start,
                        end: None,
                    });
                }

                if let Some(fts) = &fpl_tracks {
                    if album_title.is_empty() {
                        album_title = fts.first().map(|t| t.album().to_string()).unwrap_or_default();
                    }
                    if album_artist.is_empty() {
                        album_artist = fts.first().map(|t| t.artist().to_string()).unwrap_or_default();
                    }
                    if year.is_none() {
                        year = fts.first().and_then(|t| {
                            let y = t.get("date");
                            if y.is_empty() { None } else { Some(y.to_string()) }
                        });
                    }
                    if genre.is_none() {
                        genre = fts.first().and_then(|t| {
                            let g = t.get("genre");
                            if g.is_empty() { None } else { Some(g.to_string()) }
                        });
                    }
                    for (i, ft) in fts.iter().enumerate() {
                        if let Some(t) = tracks.get_mut(i) {
                            if t.title.is_empty() { t.title = ft.title().to_string(); }
                            if t.artist.is_empty() { t.artist = ft.artist().to_string(); }
                        }
                    }
                }
            } else if let Some(fts) = &fpl_tracks {
                album_title = fts.first().map(|t| t.album().to_string()).unwrap_or_default();
                album_artist = fts.first().map(|t| t.artist().to_string()).unwrap_or_default();
                year = fts.first().and_then(|t| {
                    let y = t.get("date");
                    if y.is_empty() { None } else { Some(y.to_string()) }
                });
                genre = fts.first().and_then(|t| {
                    let g = t.get("genre");
                    if g.is_empty() { None } else { Some(g.to_string()) }
                });

                for (i, ft) in fts.iter().enumerate() {
                    tracks.push(OpenlistTrack {
                        track_number: ft.tracknumber().unwrap_or(i + 1),
                        title: ft.title().to_string(),
                        artist: ft.artist().to_string(),
                        start: ft.start_seconds(),
                        end: None,
                    });
                }
            }

            if album_title.is_empty() {
                album_title = current_dir.rsplit('/').next().unwrap_or("CD Album").to_string();
            }

            tracks.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
            for i in 0..tracks.len() {
                if i + 1 < tracks.len() {
                    tracks[i].end = Some(tracks[i + 1].start);
                } else if let Some(fts) = &fpl_tracks {
                    if let Some(ft) = fts.get(i) {
                        if let Some(dur) = ft.duration {
                            if dur > 0.0 {
                                tracks[i].end = Some(tracks[i].start + dur);
                            }
                        }
                    }
                }
            }

            let disc = OpenlistCdDisc {
                audio_uri: audio_uri.clone(),
                extension: audio_ext,
                album: album_title.clone(),
                artist: album_artist,
                year,
                genre,
                size: primary_audio.1,
                modified: primary_audio.2.clone(),
                thumbnail_url,
                tracks: tracks.clone(),
            };

            openlist_cd_cache().write().unwrap().insert(audio_uri.clone(), disc);

            for t in tracks {
                let subtrack_uri = if let Some(end) = t.end {
                    format!("{}#track={}&start={:.3}&end={:.3}", audio_uri, t.track_number, t.start, end)
                } else {
                    format!("{}#track={}&start={:.3}", audio_uri, t.track_number, t.start)
                };
                all_files.push(PathBuf::from(subtrack_uri));
            }
        } else {
            let mut thumbnail_url = None;
            if let Some((img_name, _, _)) = best_image {
                let img_path = format!("{}/{}", current_dir.trim_end_matches('/'), img_name);
                if let Ok(bytes) = client.fetch_file_bytes(&img_path).await {
                    thumbnail_url = thumbnail_saver(&covers_dir, &bytes, false).ok();
                }
            }

            for (audio_name, size, modified) in audio_files {
                let audio_alist_path = format!("{}/{}", current_dir.trim_end_matches('/'), audio_name);
                let audio_uri = crate::core::remote::alist_to_openlist_uri(&audio_alist_path);
                openlist_file_cache().write().unwrap().insert(
                    audio_uri.clone(),
                    OpenlistFileInfo {
                        size,
                        modified,
                        thumbnail_url: thumbnail_url.clone(),
                    },
                );
                all_files.push(PathBuf::from(audio_uri));
            }
        }

        let _ = app.emit("import-listing", ImportListing {
            library_id,
            directory: directory.to_string(),
            found: all_files.len(),
        });
    }

    Some(Listing { files: all_files, unreadable })
}

/// Liste les fichiers audio hors du runtime async ; `None` si l'import est arrêté.
pub async fn list_files(
    app: &tauri::AppHandle,
    library_id: i64,
    directory: &str,
) -> Option<Listing> {
    if crate::core::remote::is_openlist(directory) {
        return list_openlist_files(app, library_id, directory).await;
    }
    let app = app.clone();
    let directory = directory.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let emettre = |found: usize| {
            let _ = app.emit("import-listing", ImportListing {
                library_id, directory: directory.clone(), found,
            });
        };
        let mut files: Vec<PathBuf> = Vec::new();
        let mut unreadable: Vec<PathBuf> = Vec::new();
        let mut derniere: Option<Instant> = None;
        let complet = read_dir_deep_with_progress(&directory, &mut files, &mut unreadable, &mut |found| {
            if derniere.map_or(true, |t| t.elapsed() >= std::time::Duration::from_millis(100)) {
                derniere = Some(Instant::now());
                emettre(found);
            }
            !IMPORT.is_cancel_requested()
        });
        files = crate::helper::fpl::expand_cd_tracks(files);
        emettre(files.len());
        complet.then_some(Listing { files, unreadable })
    })
    .await
    .ok()
    .flatten()
}

async fn find_or_create_dir(
    pool_api: &SqlitePool,
    library_id: i64,
    directory: &str,
) -> Result<LibraryDir, String> {
    match LibraryDirRepository::find_by_path(pool_api, library_id, directory).await {
        Ok(Some(library_dir)) => Ok(library_dir),
        Ok(None) => {
            let is_remote = crate::core::remote::is_openlist(directory);
            let name = if let Some(p) = crate::core::remote::openlist_to_alist_path(directory) {
                let trimmed = p.trim_end_matches('/');
                let base = trimmed.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or("OpenList");
                format!("OpenList: {base}")
            } else {
                PathBuf::from(directory)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Unknown")
                    .to_string()
            };
            LibraryDirRepository::insert_library_dir(pool_api, LibraryDirCreate {
                    library_id,
                    path: directory.to_string(),
                    name,
                    is_recursive: true,
                    is_active: true,
                    watch_enabled: !is_remote,
                    include_patterns: None,
                    exclude_patterns: None,
                })
                .await
                .map_err(|e| e.to_string())
        },
        Err(e) => Err(format!("Failed to find directory: {}", e)),
    }
}

/// Importe les fichiers déjà listés d'un dossier. Le rescan les liste d'avance
/// pour connaître le total de toute la bibliothèque.
pub async fn save_files_to_library(
    app: tauri::AppHandle,
    pool_api: &SqlitePool,
    library_id: i64,
    directory: String,
    files: Vec<PathBuf>,
    mut progression: Option<&mut RescanProgress>,
    jeton: &TaskToken,
) -> Result<Vec<TrackListView>, String> {

    let start: Instant = Instant::now();

    let mut tracks: Vec<TrackListView> = Vec::new();

    // declaration de mes repository
    let ctx: LibrarySaveContext = create_context(app.clone(), pool_api);

    // On ajoute le dossier (hors transaction, c'est 1 seule requête)
    let library_dir: LibraryDir = find_or_create_dir(pool_api, library_id, &directory).await?;

    // Migrations miniatures (covers → covers/albums/, artists → covers/artists/)
    migrate_old_thumbnails(&app, &ctx.covers_dir, pool_api, "covers").await?;
    migrate_old_thumbnails(&app, &ctx.covers_dir, pool_api, "artists").await?;

    let total: usize = files.len();
    log::info!("📁 {} fichiers trouvés dans {}", total, directory);

    // ─── IMPORT PAR BATCH DE 8 (analyse parallèle + DB séquentielle) ───
    //
    // Pour chaque batch de 8 fichiers :
    //   1. rayon analyse les 8 fichiers en parallèle sur tous les cores CPU
    //   2. On récupère les résultats (Vec<Result<FileAnalysisResult>>)
    //   3. On écrit chaque résultat en DB séquentiellement (une transaction par batch)
    //   4. On émet la progression fichier par fichier pendant la phase DB
    //
    // Pourquoi 8 ? C'est un bon compromis entre :
    //   - Utilisation CPU (assez de fichiers pour occuper tous les cores)
    //   - Mémoire (max 8 AudioFile + covers en RAM simultanément)
    //   - Latence de progression (pause max = temps d'analyse de 8 fichiers)

    const BATCH_SIZE: usize = 8;
    let mut processed: usize = 0;
    let mut skipped: Vec<(PathBuf, String)> = Vec::new();
    let covers_dir = ctx.covers_dir.clone();
    let mut annule = false;
    let mut ajoutes: usize = 0;
    let covers = FolderCovers::default();
    // Vide au premier import ; au rescan, les fichiers inchangés ne sont pas relus.
    let indexes = LibraryFilesRepository::indexed_by_path(pool_api, library_id)
        .await
        .unwrap_or_default();
    // Progression : au plus une toutes les 100 ms (l'interface se redessine à chacune).
    let mut derniere_emission: Option<Instant> = None;

    for chunk in files.chunks(BATCH_SIZE) {

        // Arrêt entre deux lots : ce qui est fait est validé.
        if jeton.is_cancelled() {
            annule = true;
            break;
        }

        // ── Phase 1 : Analyse parallèle (CPU-bound, sync, rayon) ──
        // Double protection :
        // 1. catch_unwind dans analyse_file_sync (par fichier)
        // 2. catch_unwind autour du batch rayon entier (si un thread crash malgré tout)
        // Si le batch crash → on retente les fichiers un par un (séquentiel)
        let analyses: Vec<(PathBuf, Etape)> = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            chunk
                .par_iter()
                .map(|file| {
                    let etape = analyse_or_reuse(file, &indexes, &covers_dir, &covers);
                    (file.clone(), etape)
                })
                .collect::<Vec<_>>()
        })) {
            Ok(results) => results,
            Err(_) => {
                log::error!("⛔ PANIC batch rayon — fallback séquentiel pour {:?}",
                    chunk.iter().filter_map(|f| f.file_name().map(|n| n.to_string_lossy().to_string())).collect::<Vec<_>>());
                chunk.iter().map(|file| {
                    let etape = analyse_or_reuse(file, &indexes, &covers_dir, &covers);
                    (file.clone(), etape)
                }).collect()
            }
        };

        // ── Phase 2 : Écriture DB séquentielle (async, transaction du lot) ──
        // On itère les résultats un par un et on écrit dans la transaction
        // La progression est émise après chaque fichier → UX fluide
        let mut tx = pool_api.begin_with("BEGIN IMMEDIATE").await
            .map_err(|e| format!("Failed to begin transaction: {}", e))?;

        for (file, etape) in analyses {
            processed += 1;

            let file_name = if let (_, Some(st)) = crate::helper::fpl::parse_subtrack_path(&file.to_string_lossy()) {
                format!("Track {:02}", st.track_number)
            } else {
                file.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("?")
                    .to_string()
            };

            // Émettre la progression (le premier et le dernier fichier passent toujours)
            let due = derniere_emission.map_or(true, |t| t.elapsed() >= Duration::from_millis(100));
            if due || processed == total {
                derniere_emission = Some(Instant::now());
                let _ = app.emit("import-progress", ImportProgress {
                    library_id,
                    directory: directory.clone(),
                    current: processed,
                    total,
                    percent: if total > 0 { (processed * 100) / total } else { 0 },
                    file_name: file_name.clone(),
                    added: ajoutes,
                });
            }

            if let Some(p) = progression.as_deref_mut() {
                p.advance(&app);
            }

            let analysis_result = match etape {
                Etape::Inchange(file_id) => {
                    match LibraryTrackRepository::find_track_view_by_file_id(&mut *tx, &file_id).await {
                        Ok(Some(vue)) => {
                            tracks.push(vue);
                            continue;
                        }
                        // Fichier en base sans morceau : incohérence, on le réanalyse.
                        _ => analyse_file_sync(&file, &covers_dir, &covers),
                    }
                }
                Etape::Analyse(result) => result,
            };

            let analysis = match analysis_result {
                Ok(a) => a,
                Err(e) => {
                    log::warn!("⚠️ Analyse ignorée {} : {}", file_name, e);
                    skipped.push((file.clone(), e));
                    continue;
                }
            };

            // Écrire le résultat analysé en DB via save_analysed_to_db
            match save_analysed_to_db(
                &mut *tx, library_id, Some(library_dir.id.clone()), analysis
            ).await {
                Ok((track, nouveau)) => {
                    ajoutes += nouveau as usize;
                    tracks.push(track);
                }
                Err(e) => {
                    log::warn!("⚠️ DB ignoré {} : {}", file_name, e);
                    skipped.push((file.clone(), e));
                }
            }
        }

        tx.commit().await
            .map_err(|e| format!("Failed to commit transaction: {}", e))?;
    }

    let elapsed = start.elapsed();
    log::info!(
        "✅ Import terminé : {} fichiers en {:.2}s ({:.0} fichiers/sec)\
         {}",
        tracks.len(),
        elapsed.as_secs_f64(),
        tracks.len() as f64 / elapsed.as_secs_f64().max(0.001),
        if skipped.is_empty() {
            String::new()
        } else {
            format!(" — {} fichier(s) ignoré(s)", skipped.len())
        }
    );

    // Mettre à jour les stats du dossier importé
    let total_size: i64 = tracks.iter()
        .map(|t| t.size)
        .sum();
    let _ = LibraryDirRepository::update_scan_result(
        pool_api, &library_dir.id,
        tracks.len() as i64, total_size,
        if annule { "cancelled" } else { "completed" }, None,
    ).await;


    //clear old directory


    // Émettre l'événement de fin au frontend
    let _ = app.emit("import-complete", ImportComplete {
        library_id,
        directory,
        total: tracks.len(),
        cancelled: annule,
        duration_ms: elapsed.as_millis(),
        skipped: skipped.len(),
    });

    Ok(tracks)
}


// ============================================================================
// ÉCRITURE DB D'UN FICHIER ANALYSÉ (phase DB, async, séquentielle)
// ============================================================================
// Prend le résultat d'analyse (CPU) et écrit tout en DB dans la transaction.
// Gère aussi le skip si le fichier est déjà indexé et inchangé.

pub(crate) async fn save_analysed_to_db(
    conn: &mut SqliteConnection,
    library_id: i64,
    library_dir_id: Option<String>,
    analysis: FileAnalysisResult,
) -> Result<(TrackListView, bool), String> {
    let now = Utc::now();

    // ─── Upsert le fichier en DB ───
    let library_file: LibraryFile = LibraryFilesRepository::insert_library_file(&mut *conn, LibraryFileCreate {
        library_id, library_dir_id, cache_id: None,
        path: analysis.path.clone(), filename: analysis.filename.clone(),
        extension: analysis.extension.clone(), size: analysis.size,
        file_hash: None, modified_at: analysis.file_modified.clone(),
        status: "pending".to_string(), is_available: true, error_message: None,
        created_at: now.clone(), updated_at: now, last_verified_at: None,
    }).await.map_err(|e| format!("Failed to insert file: {}", e))?;

    // L'upsert garde le statut d'un fichier connu.
    let nouveau = library_file.status != "indexed";

    // ─── Skip si fichier inchangé ───
    if library_file.status == "indexed" && library_file.modified_at == analysis.file_modified {
        if let Ok(Some(existing_view)) = LibraryTrackRepository::find_track_view_by_file_id(
            &mut *conn, &library_file.id
        ).await {
            return Ok((existing_view, false));
        }
    }

    // ─── Cache ───
    let audio_format_string = format!("{:?}", analysis.audio_file.audio_format);
    let data = LibraryCacheCreate {
        path: analysis.audio_file.path.clone(),
        title: analysis.audio_file.tags.title.clone(), artist: analysis.audio_file.tags.artist.clone(),
        album: analysis.audio_file.tags.album.clone(), album_artist: analysis.audio_file.tags.album_artist.clone(),
        year: analysis.audio_file.tags.year.clone(), genre: analysis.audio_file.tags.genre.clone(),
        track_number: analysis.audio_file.tags.track_number.map(|n| n as i32),
        disc_number: analysis.audio_file.tags.disc_number.map(|n| n as i32),
        duration: Some(analysis.audio_file.duration as f64), bitrate: Some(analysis.audio_file.bitrate as i32),
        bits_per_sample: Some(analysis.audio_file.bits_per_sample as i32),
        sample_rate: Some(analysis.audio_file.sample_rate as i32), channels: Some(analysis.audio_file.channels as i32),
        audio_format: Some(audio_format_string), mime_type: None,
        file_size: Some(analysis.audio_file.file_size as i64), extra_tags: None,
        thumbnail_path: analysis.thumbnail_url.clone(),
    };

    let library_cache = LibraryCacheRepository::upsert_library_cache(&mut *conn, data)
        .await.map_err(|e| format!("Failed to upsert cache: {}", e))?;

    let audio_tags = &analysis.audio_file.tags;

    // ─── Artistes (split multi-artistes) ───
    let raw_artist = audio_tags.artist.as_deref().unwrap_or("Unknown Artist");
    // Tag ARTISTS, sinon découpe d'origine corrigée par les règles des artistes multiples.
    let artist_names = artist_split::resolve(raw_artist, &artist_split::artists_tag(&audio_tags.custom_tags), &artist_split::rules());

    // Le premier artiste est le "principal" (affiché sur la track)
    let mut all_artist_ids: Vec<String> = Vec::new();
    let mut first_artist: Option<Artist> = None;
    let mut first_library_artist: Option<LibraryArtist> = None;

    for (i, artist_name) in artist_names.iter().enumerate() {
        let artist = ArtistRepository::insert_artist(&mut *conn, ArtistCreate {
            name: artist_name.clone(),
            name_normalized: normalize_name(artist_name),
            sort_name: normalize_sort_name(artist_name),
        }).await.map_err(|e| format!("Failed to insert artist: {}", e))?;

        let lib_artist = LibraryArtistRepository::insert_library_artist(&mut *conn, LibraryArtistCreate {
            library_id, artist_id: artist.id.clone(),
        }).await.map_err(|e| format!("Failed to insert library_artist: {}", e))?;

        all_artist_ids.push(artist.id.clone());
        if i == 0 {
            first_artist = Some(artist);
            first_library_artist = Some(lib_artist);
        }
    }

    let artist = first_artist.ok_or("Aucun artiste créé")?;
    let artist_id: Option<String> = Some(artist.id.clone());
    let main_artist_id: Option<String> = artist_id.clone();
    let library_artist: Option<LibraryArtist> = first_library_artist;

    // Album artist (si différent du premier track artist)
    let mut artist_album_id: Option<String> = None;
    if let Some(album_artist_raw) = analysis.audio_file.tags.album_artist.as_deref() {
        let album_artist_names = split_artists(album_artist_raw);
        for album_artist_name in &album_artist_names {
            let album_artist_normalized = normalize_name(album_artist_name);
            if album_artist_normalized != normalize_name(&artist_names[0]) {
                let album_artist = ArtistRepository::insert_artist(&mut *conn, ArtistCreate {
                    name: album_artist_name.clone(),
                    name_normalized: album_artist_normalized,
                    sort_name: normalize_sort_name(album_artist_name),
                }).await.map_err(|e| format!("Failed to insert artist (album): {}", e))?;
                let _ = LibraryArtistRepository::insert_library_artist(&mut *conn, LibraryArtistCreate {
                    library_id, artist_id: album_artist.id.clone(),
                }).await;
                // Le premier album_artist différent porte l'album — et lui
                // seul. L'écrire aussi dans `main_artist_id` donnait
                // « Various Artists » comme artiste de chaque piste d'une
                // compilation, alors que leur tag nomme un vrai artiste.
                if artist_album_id.is_none() {
                    artist_album_id = Some(album_artist.id.clone());
                }
            }
        }
    }

    // ─── Album ───
    let year: Option<i32> = audio_tags.year.as_deref().and_then(|s| s.parse::<i32>().ok());
    let genre: Option<String> = audio_tags.genre.clone();
    let album_title = audio_tags.album.as_deref().unwrap_or("Unknown").to_string();
    let album_title_normalized = normalize_name(&album_title);
    let mut library_album_id: Option<String> = None;
    let mut library_album: Option<LibraryAlbum> = None;

    // L'album appartient à son artiste d'album quand le tag en donne un.
    let proprietaire_album = artist_album_id.clone().or_else(|| main_artist_id.clone());
    let album_dir = album_root(&library_file.path);

    if let Some(proprietaire) = proprietaire_album {
        let album = LibraryAlbumRepository::insert_library_album(&mut *conn, LibraryAlbumCreate {
            library_id, artist_id: proprietaire.clone(), album_dir,
            title: album_title.clone(), title_normalized: album_title_normalized,
            year, genre, cover_url: analysis.thumbnail_url.clone(), album_type: Some("album".to_string()),
        }).await.map_err(|e| format!("Failed to insert album: {}", e))?;
        let album = switch_to_compilation(
            &mut *conn, album, &proprietaire, artist_album_id.is_some(), library_id,
        ).await?;
        library_album_id = Some(album.id.clone());
        library_album = Some(album);
    }

    // ─── Track ───
    let title = audio_tags.title.as_deref().unwrap_or(&library_file.filename).to_string();
    let disc_number = audio_tags.disc_number.unwrap_or(1) as i32;
    let track_number = audio_tags.track_number.map(|n| n as i32);
    let title_normalized = title.to_lowercase();

    // ─── 统一媒体目录：写入 metadata 与 version ───
    let uri = library_file.path.clone();
    let kind = if crate::core::remote::is_openlist(&uri) {
        "openlist"
    } else if crate::core::remote::is_netease(&uri) {
        "netease"
    } else {
        "local"
    };

    let format_str = format!("{:?}", analysis.audio_file.audio_format);
    let song_facts = crate::service::media::catalog_service::SongFacts {
        name: title.clone(),
        album_name: album_title.clone(),
        singer_name: artist.name.clone(),
        year: year.map(|y| y as i64),
        duration_ms: Some((analysis.audio_file.duration * 1000.0).round() as i64),
        cover_url: analysis.thumbnail_url.clone(),
        extra: None,
        uri: Some(uri.clone()),
        kind: Some(kind.to_string()),
        format: Some(format_str.clone()),
        bitrate: Some(analysis.audio_file.bitrate as i64),
        sample_rate: Some(analysis.audio_file.sample_rate as i64),
        size: Some(library_file.size),
        source: None,
        version_label: Some(format_str),
    };

    let _ = crate::service::media::catalog_service::upsert_song_conn(&mut *conn, &song_facts).await;

    // ─── 检查该专辑是否已包含此歌曲（同一歌曲在本地或 OpenList 的另一版本）───
    let mut duplicate_track: Option<LibraryTrack> = None;
    if let Some(ref alb_id) = library_album_id {
        let existing = if let Some(tn) = track_number {
            sqlx::query_as::<_, LibraryTrack>(
                "SELECT * FROM library_tracks WHERE library_album_id = ? AND disc_number = ? AND track_number = ? LIMIT 1"
            )
            .bind(alb_id)
            .bind(disc_number)
            .bind(tn)
            .fetch_optional(&mut *conn)
            .await
            .ok()
            .flatten()
        } else {
            None
        };

        let existing = match existing {
            Some(t) => Some(t),
            None => {
                sqlx::query_as::<_, LibraryTrack>(
                    "SELECT * FROM library_tracks WHERE library_album_id = ? AND title_normalized = ? LIMIT 1"
                )
                .bind(alb_id)
                .bind(&title_normalized)
                .fetch_optional(&mut *conn)
                .await
                .ok()
                .flatten()
            }
        };

        if let Some(et) = existing {
            if et.file_id != library_file.id {
                duplicate_track = Some(et);
            }
        }
    }

    if let Some(mut existing_track) = duplicate_track {
        // 同一专辑中已有该歌曲，这是该曲目的另一版本（如本地 vs OpenList），记录 version 而不重复插入 track
        let is_current_local = !crate::core::remote::is_openlist(&library_file.path) && !crate::core::remote::is_netease(&library_file.path);
        let existing_path: Option<String> = sqlx::query_scalar("SELECT path FROM library_files WHERE id = ?")
            .bind(&existing_track.file_id)
            .fetch_optional(&mut *conn)
            .await
            .ok()
            .flatten();
        let existing_is_remote = existing_path.as_deref().map(|p| crate::core::remote::is_openlist(p) || crate::core::remote::is_netease(p)).unwrap_or(false);

        if is_current_local && existing_is_remote {
            let _ = sqlx::query(
                "UPDATE library_tracks SET file_id = ?, cache_id = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?"
            )
            .bind(&library_file.id)
            .bind(&library_cache.id)
            .bind(&existing_track.id)
            .execute(&mut *conn)
            .await;

            existing_track.file_id = library_file.id.clone();
            existing_track.cache_id = Some(library_cache.id.clone());
        }

        let _ = LibraryFilesRepository::mark_as_indexed(
            &mut *conn, &library_file.id, analysis.file_modified.as_deref(),
        ).await;

        return Ok((to_track_list_view(&existing_track, &library_file, &library_cache, &artist, library_artist.as_ref(), library_album.as_ref()), false));
    }

    let library_track = LibraryTrackRepository::insert_library_track(&mut *conn, LibraryTrackCreate {
        library_id: library_file.library_id, file_id: library_file.id.clone(),
        cache_id: Some(library_cache.id.clone()), artist_id: main_artist_id.clone(),
        library_album_id: library_album_id.clone(), title, title_normalized,
        track_number, disc_number,
        tags: {
            // Stocker les tags SANS les images (trop lourd en base64)
            let mut tags_light = audio_tags.clone();
            tags_light.attached_images.clear();
            serde_json::to_string(&tags_light).ok()
        },
        duration: Some(analysis.audio_file.duration as f64), bitrate: Some(analysis.audio_file.bitrate as i32),
        sample_rate: Some(analysis.audio_file.sample_rate as i32),
        rating: audio_tags.rating,
    }).await.map_err(|e| format!("Failed to insert track: {}", e))?;

    // ─── Liaison artistes ↔ track (tous les artistes splittés) ───
    for aid in &all_artist_ids {
        if let Err(e) = LibraryTrackArtistRepository::insert_library_track_artist(&mut *conn, LibraryTrackArtistCreate {
            library_id, artist_id: aid.clone(), library_track_id: library_track.id.clone(),
        }).await {
            // Cette liaison porte les artistes secondaires — les « feat. », les
            // duos. Sans elle ils ne sont crédités nulle part. L'échec était
            // avalé : la table pouvait rester vide de bout en bout sans qu'une
            // seule ligne de journal ne le signale.
            log::warn!("⚠️ Liaison artiste ↔ piste refusée ({} / {}) : {}", aid, library_track.id, e);
        }
    }

    // Album artist(s) → liaison track + album
    if let Some(ref album_art_id) = artist_album_id {
        // Lier l'album artist au track si pas déjà fait
        if !all_artist_ids.contains(album_art_id) {
            let _ = LibraryTrackArtistRepository::insert_library_track_artist(&mut *conn, LibraryTrackArtistCreate {
                library_id, artist_id: album_art_id.clone(), library_track_id: library_track.id.clone(),
            }).await;
        }
        // Lier l'album artist à l'album
        if let Some(ref lib_album_id) = library_album_id {
            let _ = LibraryAlbumArtistRepository::insert_library_album_artist(&mut *conn, LibraryAlbumArtistCreate {
                library_id, artist_id: album_art_id.clone(), library_album_id: lib_album_id.clone(),
            }).await;
        }
    }

    // ─── Marquer comme indexé ───
    let _ = LibraryFilesRepository::mark_as_indexed(
        &mut *conn, &library_file.id, analysis.file_modified.as_deref(),
    ).await;

    Ok((to_track_list_view(&library_track, &library_file, &library_cache, &artist, library_artist.as_ref(), library_album.as_ref()), nouveau))
}

// Version pool — pour l'import de fichiers individuels (hors transaction)
pub async fn save_track_to_library(
    ctx: &LibrarySaveContext,
    library_id: i64,
    library_dir_id: Option<String>,
    file: String
) -> Result<TrackListView, String> {
    let mut conn = ctx.pool.acquire().await.map_err(|e| format!("Failed to acquire connection: {}", e))?;
    save_track_to_library_tx(&mut *conn, &ctx.covers_dir, library_id, library_dir_id, file).await
}

// Version transactionnelle — reçoit &mut SqliteConnection de la transaction
// Chaque appel utilise &mut *conn (reborrow) pour ne pas consommer la connexion
pub async fn save_track_to_library_tx(
    conn: &mut SqliteConnection,
    covers_dir: &PathBuf,
    library_id: i64,
    library_dir_id: Option<String>,
    file: String
) -> Result<TrackListView, String> {

        let file_buf: PathBuf = PathBuf::from(&file);

        // ─── ÉTAPE 1 : Lire les métadonnées du système de fichiers ───
        // std::fs::metadata() est très rapide (~0.01ms) car il lit juste l'inode
        // On récupère : taille du fichier + date de dernière modification
        let path_buf_file: PathBuf = PathBuf::from(&file);
        let filename: String = path_buf_file.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
        let extension: String = path_buf_file.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).unwrap_or_default();
        let metadata = std::fs::metadata(&file).map_err(|e| format!("Failed to read file metadata: {}", e))?;
        let size: i64 = metadata.len() as i64;

        // Convertir SystemTime en timestamp string pour stockage en DB
        // UNIX_EPOCH = 1er janvier 1970, on calcule les secondes écoulées depuis
        let file_modified: Option<String> = metadata.modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs().to_string());

        let now = Utc::now();

        // ─── ÉTAPE 2 : Upsert le fichier en DB ──────────────────────
        // ON CONFLICT(library_id, path) → si le fichier existe déjà, on retourne la ligne existante
        // On passe le modified_at du disque pour les nouveaux fichiers
        let library_file: LibraryFile = LibraryFilesRepository::insert_library_file(&mut *conn, LibraryFileCreate {
            library_id, library_dir_id, cache_id: None,
            path: file.clone(), filename, extension, size,
            file_hash: None, modified_at: file_modified.clone(),
            status: "pending".to_string(), is_available: true, error_message: None,
            created_at: now.clone(), updated_at: now, last_verified_at: None,
        }).await.map_err(|e| format!("Failed to insert file: {}", e))?;

        // ─── ÉTAPE 3 : Skip si fichier inchangé ─────────────────────
        // Comparer la date de modification du fichier sur disque vs en base
        // Si identiques ET le fichier a déjà été indexé (status != "pending")
        // → Le fichier n'a pas changé depuis le dernier import
        // → On récupère le TrackListView existant depuis la DB (1 requête SQL rapide)
        // → On économise l'analyse audio complète (symphonia ~5-50ms par fichier)
        if library_file.status == "indexed"
            && library_file.modified_at == file_modified
        {
            // Le fichier est déjà importé et n'a pas changé → skip l'analyse
            if let Ok(Some(existing_view)) = LibraryTrackRepository::find_track_view_by_file_id(
                &mut *conn, &library_file.id
            ).await {
                return Ok(existing_view);
            }
            // Si on ne trouve pas le track (données incohérentes), on continue l'import normal
        }

        // ─── ÉTAPE 4 : Analyse audio (seulement si fichier nouveau ou modifié) ───
        // C'est l'opération la plus coûteuse : symphonia ouvre le fichier, lit les headers,
        // parse les tags ID3/Vorbis/FLAC, extrait les images embarquées, calcule la durée
        let audio_file: AudioFile = AudioAnalyser::analyse_for_scan(&file_buf).map_err(|e| e.to_string())?;

        let thumbnail_url: Option<String> = audio_file.tags.attached_images.first().and_then(|img| {
            if img.image_data.is_empty() { return None; }
            thumbnail_saver(covers_dir, &img.image_data, false).ok()
        });

        // --- Cache ---
        let audio_format_string: String = format!("{:?}", audio_file.audio_format);
        let data: LibraryCacheCreate = LibraryCacheCreate {
            path: audio_file.path.clone(),
            title: audio_file.tags.title.clone(), artist: audio_file.tags.artist.clone(),
            album: audio_file.tags.album.clone(), album_artist: audio_file.tags.album_artist.clone(),
            year: audio_file.tags.year.clone(), genre: audio_file.tags.genre.clone(),
            track_number: audio_file.tags.track_number.map(|n| n as i32),
            disc_number: audio_file.tags.disc_number.map(|n| n as i32),
            duration: Some(audio_file.duration as f64), bitrate: Some(audio_file.bitrate as i32),
            bits_per_sample: Some(audio_file.bits_per_sample as i32),
            sample_rate: Some(audio_file.sample_rate as i32), channels: Some(audio_file.channels as i32),
            audio_format: Some(audio_format_string), mime_type: None,
            file_size: Some(audio_file.file_size as i64), extra_tags: None,
            thumbnail_path: thumbnail_url.clone(),
        };

        let library_cache: LibraryCache = LibraryCacheRepository::upsert_library_cache(&mut *conn, data)
            .await.map_err(|e| format!("Failed to upsert cache: {}", e))?;

        let audio_tags: &AudioTags = &audio_file.tags;

        // ─── Artistes (split multi-artistes) ───
        let raw_artist = audio_tags.artist.as_deref().unwrap_or("Unknown Artist");
        let artist_names = artist_split::resolve(raw_artist, &artist_split::artists_tag(&audio_tags.custom_tags), &artist_split::rules());

        let mut all_artist_ids: Vec<String> = Vec::new();
        let mut first_artist: Option<Artist> = None;
        let mut first_library_artist: Option<LibraryArtist> = None;

        for (i, artist_name) in artist_names.iter().enumerate() {
            let artist = ArtistRepository::insert_artist(&mut *conn, ArtistCreate {
                name: artist_name.clone(),
                name_normalized: normalize_name(artist_name),
                sort_name: normalize_sort_name(artist_name),
            }).await.map_err(|e| format!("Failed to insert artist: {}", e))?;

            let lib_artist = LibraryArtistRepository::insert_library_artist(&mut *conn, LibraryArtistCreate {
                library_id, artist_id: artist.id.clone(),
            }).await.map_err(|e| format!("Failed to insert library_artist: {}", e))?;

            all_artist_ids.push(artist.id.clone());
            if i == 0 {
                first_artist = Some(artist);
                first_library_artist = Some(lib_artist);
            }
        }

        let artist = first_artist.ok_or("Aucun artiste créé")?;
        let artist_id: Option<String> = Some(artist.id.clone());
        let main_artist_id: Option<String> = artist_id.clone();
        let library_artist: Option<LibraryArtist> = first_library_artist;

        let mut artist_album_id: Option<String> = None;
        if let Some(album_artist_raw) = audio_file.tags.album_artist.as_deref() {
            let album_artist_names = split_artists(album_artist_raw);
            for album_artist_name in &album_artist_names {
                let album_artist_normalized = normalize_name(album_artist_name);
                if album_artist_normalized != normalize_name(&artist_names[0]) {
                    let album_artist = ArtistRepository::insert_artist(&mut *conn, ArtistCreate {
                        name: album_artist_name.clone(),
                        name_normalized: album_artist_normalized,
                        sort_name: normalize_sort_name(album_artist_name),
                    }).await.map_err(|e| format!("Failed to insert artist (album): {}", e))?;
                    let _ = LibraryArtistRepository::insert_library_artist(&mut *conn, LibraryArtistCreate {
                        library_id, artist_id: album_artist.id.clone(),
                    }).await;
                    // Porte l'album, et lui seul — voir `save_analysed_to_db`.
                    if artist_album_id.is_none() {
                        artist_album_id = Some(album_artist.id.clone());
                    }
                }
            }
        }

        // --- Album ---
        let year: Option<i32> = audio_tags.year.as_deref().and_then(|s| s.parse::<i32>().ok());
        let genre: Option<String> = audio_tags.genre.clone();
        let album_title: String = audio_tags.album.as_deref().unwrap_or("Unknown").to_string();
        let album_title_normalized = normalize_name(&album_title);
        let mut library_album_id: Option<String> = None;
        let mut library_album: Option<LibraryAlbum> = None;

        let proprietaire_album = artist_album_id.clone().or_else(|| main_artist_id.clone());
        let album_dir = album_root(&library_file.path);

        if let Some(proprietaire) = proprietaire_album {
            let album: LibraryAlbum = LibraryAlbumRepository::insert_library_album(&mut *conn, LibraryAlbumCreate {
                library_id, artist_id: proprietaire.clone(), album_dir,
                title: album_title.clone(), title_normalized: album_title_normalized,
                year, genre, cover_url: thumbnail_url.clone(), album_type: Some("album".to_string()),
            }).await.map_err(|e| format!("Failed to insert album: {}", e))?;
            let album = switch_to_compilation(
                &mut *conn, album, &proprietaire, artist_album_id.is_some(), library_id,
            ).await?;
            library_album_id = Some(album.id.clone());
            library_album = Some(album);
        }

        // --- Track (upsert — 1 requête au lieu de SELECT + INSERT) ---
        let title = audio_tags.title.as_deref().unwrap_or(&library_file.filename).to_string();
        let disc_number = audio_tags.disc_number.unwrap_or(1) as i32;
        let track_number = audio_tags.track_number.map(|n| n as i32);
        let title_normalized = title.to_lowercase();

        let library_track: LibraryTrack = LibraryTrackRepository::insert_library_track(&mut *conn, LibraryTrackCreate {
            library_id: library_file.library_id, file_id: library_file.id.clone(),
            cache_id: Some(library_cache.id.clone()), artist_id: main_artist_id.clone(),
            library_album_id: library_album_id.clone(), title, title_normalized,
            track_number, disc_number,
            tags: {
                let mut tags_light = audio_tags.clone();
                tags_light.attached_images.clear();
                serde_json::to_string(&tags_light).ok()
            },
            duration: Some(audio_file.duration as f64), bitrate: Some(audio_file.bitrate as i32),
            sample_rate: Some(audio_file.sample_rate as i32),
            rating: audio_tags.rating,
        }).await.map_err(|e| format!("Failed to insert track: {}", e))?;

        // ─── Liaison artistes ↔ track (tous les artistes splittés) ───
        for aid in &all_artist_ids {
            if let Err(e) = LibraryTrackArtistRepository::insert_library_track_artist(&mut *conn, LibraryTrackArtistCreate {
                library_id, artist_id: aid.clone(), library_track_id: library_track.id.clone(),
            }).await {
                log::warn!("⚠️ Liaison artiste ↔ piste refusée ({} / {}) : {}", aid, library_track.id, e);
            }
        }

        if let Some(ref album_art_id) = artist_album_id {
            if !all_artist_ids.contains(album_art_id) {
                let _ = LibraryTrackArtistRepository::insert_library_track_artist(&mut *conn, LibraryTrackArtistCreate {
                    library_id, artist_id: album_art_id.clone(), library_track_id: library_track.id.clone(),
                }).await;
            }
            if let Some(ref lib_album_id) = library_album_id {
                let _ = LibraryAlbumArtistRepository::insert_library_album_artist(&mut *conn, LibraryAlbumArtistCreate {
                    library_id, artist_id: album_art_id.clone(), library_album_id: lib_album_id.clone(),
                }).await;
            }
        }

        // ─── ÉTAPE FINALE : Marquer le fichier comme "indexed" ────────
        // On met à jour le status et le modified_at pour que le prochain scan
        // puisse détecter que ce fichier a déjà été traité et n'a pas changé
        let _ = LibraryFilesRepository::mark_as_indexed(
            &mut *conn,
            &library_file.id,
            file_modified.as_deref(),
        ).await;

        Ok(to_track_list_view(&library_track, &library_file, &library_cache, &artist, library_artist.as_ref(), library_album.as_ref()))
}

/// Deux artistes sous le même toit et aucun tag « artiste de l'album » pour
/// trancher : c'est une compilation, pas l'album du premier indexé.
async fn switch_to_compilation(
    conn: &mut sqlx::SqliteConnection,
    album: LibraryAlbum,
    proprietaire_voulu: &str,
    tag_present: bool,
    library_id: i64,
) -> Result<LibraryAlbum, String> {
    if tag_present || album.artist_id == proprietaire_voulu || album.album_type == "compilation" {
        return Ok(album);
    }

    let divers = ArtistRepository::insert_artist(&mut *conn, ArtistCreate {
        name: "Various Artists".to_string(),
        name_normalized: normalize_name("Various Artists"),
        sort_name: normalize_sort_name("Various Artists"),
    }).await.map_err(|e| format!("Artiste « Various Artists » : {e}"))?;
    let _ = LibraryArtistRepository::insert_library_artist(&mut *conn, LibraryArtistCreate {
        library_id, artist_id: divers.id.clone(),
    }).await;

    let mut pose = LibraryAlbumRepository::set_owner(&mut *conn, &album.id, &divers.id, "compilation").await;
    // Une autre compilation porte déjà ce titre dans un autre dossier : seul
    // l'index de compatibilité 0.2.4 s'y oppose, il cède.
    if matches!(&pose, Err(sqlx::Error::Database(e)) if e.is_unique_violation()) {
        log::info!("Index de compatibilité 0.2.4 retiré : deux compilations « {} »", album.title);
        if LibraryAlbumRepository::drop_compat_index(&mut *conn).await.is_ok() {
            pose = LibraryAlbumRepository::set_owner(&mut *conn, &album.id, &divers.id, "compilation").await;
        }
    }
    // Un regroupement manqué ne vaut pas un fichier perdu : la piste reste indexée.
    if let Err(e) = pose {
        log::warn!("⚠️ Passage en compilation refusé pour « {} » : {e}", album.title);
        return Ok(album);
    }

    Ok(LibraryAlbum { artist_id: divers.id, album_type: "compilation".to_string(), ..album })
}

/// Assure qu'un morceau (local, NetEase, ou OpenList) existe dans la bibliothèque musicale
/// (library_files, library_tracks, artists, library_albums, metadata, version).
/// Si profil_id est fourni et que le morceau est dans track_liked, favorite est positionné à true (1).
pub async fn ensure_track_in_library(
    pool: &SqlitePool,
    path: &str,
    profil_id: Option<i64>,
) -> Result<String, String> {
    // 1. Déjà présent dans library_files / library_tracks ?
    let existing_file = LibraryFilesRepository::find_by_path_any(pool, path).await.ok().flatten();
    if let Some(file) = existing_file {
        if let Ok(Some(tr)) = LibraryTrackRepository::find_by_file_id(pool, &file.id).await {
            let tr_title_norm = tr.title_normalized.clone();
            let tr_title = tr.title.clone();
            let is_fav = if let Some(pid) = profil_id {
                sqlx::query_scalar::<_, i64>(
                    r#"
                    SELECT 1 FROM track_liked tl
                    WHERE tl.profil_id = ?
                      AND (
                          tl.path = ?
                          OR tl.path IN (
                              SELECT v2.uri FROM version v1
                              JOIN version v2 ON v1.media_id = v2.media_id
                              WHERE v1.uri = ?
                          )
                          OR EXISTS (
                              SELECT 1 FROM library_tracks lt
                              JOIN library_files lf ON lf.id = lt.file_id
                              WHERE lf.path = tl.path AND lt.title_normalized = ?
                          )
                          OR EXISTS (
                              SELECT 1 FROM library_cache lc
                              WHERE lc.id = tl.library_cache_id AND lc.title = ?
                          )
                      )
                    LIMIT 1
                    "#
                )
                .bind(pid)
                .bind(path)
                .bind(path)
                .bind(&tr_title_norm)
                .bind(&tr_title)
                .fetch_optional(pool)
                .await
                .unwrap_or(None)
                .is_some()
            } else {
                sqlx::query_scalar::<_, i64>(
                    r#"
                    SELECT 1 FROM track_liked tl
                    WHERE (
                        tl.path = ?
                        OR tl.path IN (
                            SELECT v2.uri FROM version v1
                            JOIN version v2 ON v1.media_id = v2.media_id
                            WHERE v1.uri = ?
                        )
                        OR EXISTS (
                            SELECT 1 FROM library_tracks lt
                            JOIN library_files lf ON lf.id = lt.file_id
                            WHERE lf.path = tl.path AND lt.title_normalized = ?
                        )
                        OR EXISTS (
                            SELECT 1 FROM library_cache lc
                            WHERE lc.id = tl.library_cache_id AND lc.title = ?
                        )
                    )
                    LIMIT 1
                    "#
                )
                .bind(path)
                .bind(path)
                .bind(&tr_title_norm)
                .bind(&tr_title)
                .fetch_optional(pool)
                .await
                .unwrap_or(None)
                .is_some()
            };
            if is_fav && !tr.favorite {
                let _ = sqlx::query("UPDATE library_tracks SET favorite = 1, updated_at = CURRENT_TIMESTAMP WHERE id = ?")
                    .bind(&tr.id)
                    .execute(pool)
                    .await;
            }
            return Ok(tr.id);
        }
    }

    // 2. Découverte des métadonnées
    let mut title: Option<String> = None;
    let mut artist_name: Option<String> = None;
    let mut album_name: Option<String> = None;
    let mut duration_sec: Option<f64> = None;
    let mut cover_url: Option<String> = None;
    let mut cache_id: Option<i64> = None;
    let mut file_size: Option<i64> = None;

    if let Ok(Some((media_id, _format, dur_ms))) = sqlx::query_as::<_, (String, Option<String>, Option<i64>)>(
        "SELECT media_id, format, duration_ms FROM version WHERE uri = ? LIMIT 1"
    ).bind(path).fetch_optional(pool).await {
        if let Some(dur) = dur_ms {
            duration_sec = Some(dur as f64 / 1000.0);
        }
        if let Ok(Some((m_name, m_alb, m_art, m_cov))) = sqlx::query_as::<_, (String, Option<String>, Option<String>, Option<String>)>(
            "SELECT name, album_name, singer_name, cover_url FROM metadata WHERE media_id = ? LIMIT 1"
        ).bind(&media_id).fetch_optional(pool).await {
            title = Some(m_name);
            album_name = m_alb;
            artist_name = m_art;
            cover_url = m_cov;
        }
    }

    if let Ok(Some(cache)) = LibraryCacheRepository::find_by_path(pool, path).await {
        cache_id = Some(cache.id);
        if title.is_none() && cache.title.is_some() { title = cache.title; }
        if artist_name.is_none() && cache.artist.is_some() { artist_name = cache.artist; }
        if album_name.is_none() && cache.album.is_some() { album_name = cache.album; }
        if duration_sec.is_none() && cache.duration.is_some() { duration_sec = cache.duration; }
        if cover_url.is_none() && cache.thumbnail_path.is_some() { cover_url = cache.thumbnail_path; }
        if file_size.is_none() && cache.file_size.is_some() { file_size = cache.file_size; }
    }

    if title.is_none() && path.starts_with("netease://") {
        if let Some(cid) = crate::musicapi::commands::hydrate_netease_path(pool, path).await {
            cache_id = Some(cid);
            if let Ok(Some(cache)) = LibraryCacheRepository::find_by_path(pool, path).await {
                if cache.title.is_some() { title = cache.title; }
                if cache.artist.is_some() { artist_name = cache.artist; }
                if cache.album.is_some() { album_name = cache.album; }
                if cache.duration.is_some() { duration_sec = cache.duration; }
                if cache.thumbnail_path.is_some() { cover_url = cache.thumbnail_path; }
            }
        }
    }

    if title.is_none() {
        if let Ok(Some((pst_title, pst_art, pst_alb, pst_dur))) = sqlx::query_as::<_, (Option<String>, Option<String>, Option<String>, Option<f64>)>(
            "SELECT title, artist, album, duration FROM playlist_source_tracks WHERE path = ? LIMIT 1"
        ).bind(path).fetch_optional(pool).await {
            if pst_title.is_some() { title = pst_title; }
            if pst_art.is_some() { artist_name = pst_art; }
            if pst_alb.is_some() { album_name = pst_alb; }
            if pst_dur.is_some() { duration_sec = pst_dur; }
        }
    }

    // Repli : décodage netease ou nom du fichier
    let final_title = if let Some(t) = title {
        t
    } else if let Some(stripped) = path.strip_prefix("netease://") {
        if let Some((_id_part, name_part)) = stripped.split_once('/') {
            urlencoding::decode(name_part).unwrap_or(std::borrow::Cow::Borrowed(name_part)).into_owned()
        } else {
            stripped.to_string()
        }
    } else {
        std::path::Path::new(path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(path)
            .to_string()
    };

    let final_artist = artist_name.unwrap_or_else(|| "Unknown Artist".to_string());
    let final_album = album_name.unwrap_or_else(|| "Unknown Album".to_string());
    let final_duration = duration_sec.unwrap_or(0.0);

    // 3. Bibliothèque par défaut
    let library_id: i64 = sqlx::query_scalar("SELECT id FROM library WHERE server_id IS NULL OR server_id = 0 ORDER BY id ASC LIMIT 1")
        .fetch_optional(pool)
        .await
        .map_err(|e| e.to_string())?
        .unwrap_or(1);

    // 4. Artiste
    let artist_norm = normalize_name(&final_artist);
    let artist_sort = normalize_sort_name(&final_artist);
    let artist = ArtistRepository::insert_artist(
        pool,
        ArtistCreate {
            name: final_artist.clone(),
            name_normalized: artist_norm.clone(),
            sort_name: artist_sort,
        }
    ).await.map_err(|e| format!("Failed to insert artist: {}", e))?;

    let _ = LibraryArtistRepository::insert_library_artist(
        pool,
        LibraryArtistCreate {
            library_id,
            artist_id: artist.id.clone(),
        }
    ).await;

    // 5. Album
    let album_norm = normalize_name(&final_album);
    let album_dir = if crate::core::remote::is_openlist(path) || (!path.starts_with("netease://") && !path.starts_with("http")) {
        album_root(path)
    } else {
        format!("netease://album/{}", album_norm)
    };

    let album = {
        let mut conn = pool.acquire().await.map_err(|e| format!("Failed to acquire connection: {}", e))?;
        LibraryAlbumRepository::insert_library_album(
            &mut *conn,
            LibraryAlbumCreate {
                library_id,
                artist_id: artist.id.clone(),
                album_dir,
                title: final_album.clone(),
                title_normalized: album_norm,
                year: None,
                genre: None,
                cover_url: cover_url.clone(),
                album_type: Some("album".to_string()),
            }
        ).await.map_err(|e| format!("Failed to insert album: {}", e))?
    };

    let _ = LibraryAlbumArtistRepository::insert_library_album_artist(
        pool,
        LibraryAlbumArtistCreate {
            library_id,
            library_album_id: album.id.clone(),
            artist_id: artist.id.clone(),
        }
    ).await;

    // 6. library_files
    let filename = std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path).to_string();
    let ext = std::path::Path::new(path).extension().and_then(|s| s.to_str()).unwrap_or("").to_string();
    let now = chrono::Utc::now();

    let lib_file = LibraryFilesRepository::insert_library_file(
        pool,
        LibraryFileCreate {
            library_id,
            library_dir_id: None,
            cache_id,
            path: path.to_string(),
            filename: filename.clone(),
            extension: ext.clone(),
            size: file_size.unwrap_or(0),
            file_hash: None,
            modified_at: None,
            status: "indexed".to_string(),
            is_available: true,
            error_message: None,
            created_at: now,
            updated_at: now,
            last_verified_at: None,
        }
    ).await.map_err(|e| format!("Failed to insert library_file: {}", e))?;

    // 7. library_tracks
    let title_norm = normalize_name(&final_title);
    let song_mid = crate::core::media_id::song_id(&final_title, &final_album, &final_artist);

    let is_favorite = if let Some(pid) = profil_id {
        sqlx::query_scalar::<_, i64>(
            r#"
            SELECT 1 FROM track_liked tl
            WHERE tl.profil_id = ?
              AND (
                  tl.path = ?
                  OR tl.path IN (
                      SELECT v2.uri FROM version v1
                      JOIN version v2 ON v1.media_id = v2.media_id
                      WHERE v1.uri = ?
                  )
                  OR tl.path IN (
                      SELECT uri FROM version WHERE media_id = ?
                  )
                  OR EXISTS (
                      SELECT 1 FROM library_tracks lt
                      JOIN library_files lf ON lf.id = lt.file_id
                      WHERE lf.path = tl.path AND lt.title_normalized = ?
                  )
                  OR EXISTS (
                      SELECT 1 FROM library_cache lc
                      WHERE lc.id = tl.library_cache_id AND lc.title = ?
                  )
              )
            LIMIT 1
            "#
        )
        .bind(pid)
        .bind(path)
        .bind(path)
        .bind(&song_mid)
        .bind(&title_norm)
        .bind(&final_title)
        .fetch_optional(pool)
        .await
        .unwrap_or(None)
        .is_some()
    } else {
        sqlx::query_scalar::<_, i64>(
            r#"
            SELECT 1 FROM track_liked tl
            WHERE (
                tl.path = ?
                OR tl.path IN (
                    SELECT v2.uri FROM version v1
                    JOIN version v2 ON v1.media_id = v2.media_id
                    WHERE v1.uri = ?
                )
                OR tl.path IN (
                    SELECT uri FROM version WHERE media_id = ?
                )
                OR EXISTS (
                    SELECT 1 FROM library_tracks lt
                    JOIN library_files lf ON lf.id = lt.file_id
                    WHERE lf.path = tl.path AND lt.title_normalized = ?
                )
                OR EXISTS (
                    SELECT 1 FROM library_cache lc
                    WHERE lc.id = tl.library_cache_id AND lc.title = ?
                )
            )
            LIMIT 1
            "#
        )
        .bind(path)
        .bind(path)
        .bind(&song_mid)
        .bind(&title_norm)
        .bind(&final_title)
        .fetch_optional(pool)
        .await
        .unwrap_or(None)
        .is_some()
    };
    let lib_track = LibraryTrackRepository::insert_library_track(
        pool,
        LibraryTrackCreate {
            library_id,
            file_id: lib_file.id.clone(),
            cache_id,
            artist_id: Some(artist.id.clone()),
            library_album_id: Some(album.id.clone()),
            title: final_title.clone(),
            title_normalized: title_norm,
            track_number: None,
            disc_number: 1,
            tags: None,
            duration: Some(final_duration),
            bitrate: None,
            sample_rate: None,
            rating: None,
        }
    ).await.map_err(|e| format!("Failed to insert library_track: {}", e))?;

    if is_favorite {
        let _ = sqlx::query("UPDATE library_tracks SET favorite = 1, updated_at = CURRENT_TIMESTAMP WHERE id = ?")
            .bind(&lib_track.id)
            .execute(pool)
            .await;
    }

    let _ = LibraryTrackArtistRepository::insert_library_track_artist(
        pool,
        LibraryTrackArtistCreate {
            library_track_id: lib_track.id.clone(),
            artist_id: artist.id.clone(),
            library_id,
        }
    ).await;

    // 8. Enregistrer dans le catalogue unifié
    let facts = crate::service::media::catalog_service::SongFacts {
        name: final_title,
        album_name: final_album,
        singer_name: final_artist,
        year: None,
        duration_ms: Some((final_duration * 1000.0).round() as i64),
        cover_url,
        extra: None,
        uri: Some(path.to_string()),
        kind: Some(crate::service::media::catalog_service::kind_from_uri(path).to_string()),
        format: if ext.is_empty() { None } else { Some(ext.to_uppercase()) },
        bitrate: None,
        sample_rate: None,
        size: file_size,
        source: None,
        version_label: if ext.is_empty() { None } else { Some(ext.to_uppercase()) },
    };
    let _ = crate::service::media::catalog_service::upsert_song(pool, &facts).await;

    Ok(lib_track.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    /// Deux compilations du même titre dans deux dossiers, sans tag « artiste
    /// de l'album » : la seconde heurtait l'index 0.2.4 et ses pistes tombaient.
    #[tokio::test]
    async fn two_compilations_with_the_same_title_stay_indexed() {
        let pool = SqlitePoolOptions::new().max_connections(1)
            .connect("sqlite::memory:").await.expect("base mémoire");
        sqlx::migrate!("./SQL/").run(&pool).await.expect("migrations");
        sqlx::query("INSERT OR IGNORE INTO profil (id, name) VALUES (1, 'Socle')").execute(&pool).await.unwrap();
        sqlx::query("INSERT OR IGNORE INTO library (id, profil_id, name) VALUES (1, 1, 'test')").execute(&pool).await.unwrap();
        for (id, nom) in [("a1", "Ricchi e Poveri"), ("a2", "Al Bano"), ("a3", "Pooh"), ("a4", "Matia Bazar")] {
            sqlx::query("INSERT INTO artists (id, name, name_normalized, sort_name) VALUES (?, ?, ?, ?)")
                .bind(id).bind(nom).bind(nom.to_lowercase()).bind(nom).execute(&pool).await.unwrap();
        }
        sqlx::query(crate::repository::library::library_album_repository::INDEX_COMPAT_0_2_4)
            .execute(&pool).await.unwrap();

        let mut conn = pool.acquire().await.unwrap();
        let mut poser = async |dir: &str, artiste: &str| {
            let album = LibraryAlbumRepository::insert_library_album(&mut *conn, LibraryAlbumCreate {
                library_id: 1, artist_id: artiste.into(), album_dir: dir.into(),
                title: "Amore".into(), title_normalized: "amore".into(),
                year: None, genre: None, cover_url: None, album_type: None,
            }).await.expect("album");
            switch_to_compilation(&mut *conn, album, artiste, false, 1).await
        };

        poser(r"E:\M\Amore 1", "a1").await.expect("1re piste");
        let un = poser(r"E:\M\Amore 1", "a2").await.expect("1re compilation");
        poser(r"E:\M\Amore 2", "a3").await.expect("1re piste, 2e dossier");
        let deux = poser(r"E:\M\Amore 2", "a4").await.expect("la 2e compilation ne doit pas faire échouer la piste");

        assert_eq!(deux.album_type, "compilation");
        assert_ne!(un.id, deux.id, "un dossier, un album");
    }

    #[test]
    fn test_parse_openlist_filename() {
        assert_eq!(
            parse_openlist_filename("01. 周杰伦 - 晴天.flac"),
            (Some("周杰伦".to_string()), "晴天".to_string(), Some(1))
        );
        assert_eq!(
            parse_openlist_filename("02 - 七里香.mp3"),
            (None, "七里香".to_string(), Some(2))
        );
        assert_eq!(
            parse_openlist_filename("稻香.flac"),
            (None, "稻香".to_string(), None)
        );
        assert_eq!(
            parse_openlist_filename("王赫野 - 大风吹.wav"),
            (Some("王赫野".to_string()), "大风吹".to_string(), None)
        );
    }

    #[tokio::test]
    async fn test_ensure_track_in_library_creates_files_and_tracks() {
        let pool = SqlitePoolOptions::new().max_connections(1)
            .connect("sqlite::memory:").await.expect("base mémoire");
        sqlx::migrate!("./SQL/").run(&pool).await.expect("migrations");
        sqlx::query("INSERT OR IGNORE INTO profil (id, name) VALUES (1, 'TestProfil')").execute(&pool).await.unwrap();
        sqlx::query("INSERT OR IGNORE INTO library (id, profil_id, name) VALUES (1, 1, 'test')").execute(&pool).await.unwrap();

        // 1. Liked track inserted into track_liked
        let netease_path = "netease://186016/%E6%99%B4%E5%A4%A9";
        crate::repository::playlist::track_liked_repository::TrackLikedRepository::insert_track_liked(
            &pool, netease_path, 1, None
        ).await.unwrap();

        // 2. ensure_track_in_library
        let track_id = ensure_track_in_library(&pool, netease_path, Some(1)).await.expect("ensure track");

        // Verify library_track is created and favorite is true
        let tr = sqlx::query_as::<_, LibraryTrack>("SELECT * FROM library_tracks WHERE id = ?")
            .bind(&track_id)
            .fetch_one(&pool)
            .await
            .expect("track found");
        assert_eq!(tr.title, "晴天");
        assert!(tr.favorite, "favorite should be true because it is in track_liked");
        assert!(tr.library_album_id.is_some(), "album should be assigned");
        assert!(tr.artist_id.is_some(), "artist should be assigned");

        // Verify openlist kind
        let openlist_uri = "openlist:///music/周杰伦/JAY/晴天.flac";
        assert_eq!(crate::service::media::catalog_service::kind_from_uri(openlist_uri), "openlist");

        // Ensure openlist track in library
        let openlist_tid = ensure_track_in_library(&pool, openlist_uri, Some(1)).await.expect("ensure openlist track");
        let tr_openlist = sqlx::query_as::<_, LibraryTrack>("SELECT * FROM library_tracks WHERE id = ?")
            .bind(&openlist_tid)
            .fetch_one(&pool)
            .await
            .expect("openlist track found");
        assert_eq!(tr_openlist.title, "晴天");
        assert!(tr_openlist.favorite, "openlist track should inherit favorite from liked netease track sharing media_id");

        // Verify deduplication in track_liked
        // If an openlist track was also inserted into track_liked:
        crate::repository::playlist::track_liked_repository::TrackLikedRepository::insert_track_liked(
            &pool, openlist_uri, 1, None
        ).await.unwrap();

        let liked_tracks = crate::repository::playlist::track_liked_repository::TrackLikedRepository::find_all_by_profile(
            &pool, 1, None
        ).await.unwrap();
        assert_eq!(liked_tracks.len(), 1, "find_all_by_profile should deduplicate openlist duplicate when netease track is present");
        assert_eq!(liked_tracks[0].path, netease_path);
    }
}
