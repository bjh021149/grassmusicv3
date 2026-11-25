use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use tauri::{AppHandle, Emitter, Manager};

use crate::core::audio_analyser::audio_analyser::AudioAnalyser;
use crate::core::audio_player::audio_player::AudioPlayer;
use crate::commands::playback::playback;
use crate::entity::audio::audio_file::AudioFile;
use crate::helper::files::reader::read_dir_deep;
use crate::service::podcast::podcast_service;
use crate::service::external_server::track_service;
use crate::state::AppState;

pub static AUDIO_PLAYER: OnceLock<Arc<Mutex<AudioPlayer>>> = OnceLock::new();
/// Dernière demande de lecture : une préparation d'épisode dépassée ne lance plus rien.
static PLAY_REQUEST: AtomicU64 = AtomicU64::new(0);

#[tauri::command]
pub async fn open_file(app: AppHandle, path: String) -> AudioFile {
    log::debug!("Fichier sélectionné : {}", path);

    let pool = &app.state::<AppState>().pool;
    // Morceau d'un serveur : sa fiche vient de la synchronisation.
    if let Some(file) = track_service::audio_file(pool, &path).await {
        return file;
    }

    // 检查是否为 CD 分轨逻辑路径（含 #track=N&start=...）
    let (real_path, subtrack) = crate::helper::fpl::parse_subtrack_path(&path);
    if let Some(st) = subtrack {
        if let Ok(Some(cache)) = crate::repository::library::library_cache_repository::LibraryCacheRepository::find_by_path(pool, &path).await {
            let mut af = AudioFile::default();
            af.path = path;
            af.tags.title = cache.title;
            af.tags.artist = cache.artist;
            af.tags.album = cache.album;
            af.tags.track_number = cache.track_number.and_then(|n| u16::try_from(n).ok());
            af.duration = cache.duration.unwrap_or(0.0) as f32;
            if let Some(src) = cache.thumbnail_path.as_deref().and_then(|c| crate::helper::library::thumbnail_helper::cover_data_url(std::path::Path::new(c))) {
                af.tags.attached_images.push(crate::entity::audio::audio_tags::AttachedImage::cover(src));
            }
            return af;
        }

        if let Ok(mut af) = AudioAnalyser::analyse_audio_file(&real_path) {
            af.path = path.clone();
            if let Some(dur) = st.duration() {
                af.duration = dur as f32;
            }
            af.tags.track_number = Some(st.track_number as u16);
            return af;
        }
    }

    let path_file: PathBuf = PathBuf::from(path);

    // Épisode de podcast : sa fiche vient de la base, le fichier n'est peut-être pas encore là.
    if let Some(file) = podcast_service::audio_file(pool, &path_file).await {
        return file;
    }

    let result_audio_file: Result<AudioFile, Box<dyn Error>> =
        AudioAnalyser::analyse_audio_file(&path_file);

    match result_audio_file {
        Ok(audio_file) => {
            log::debug!("✅ Analyse réussie : {}", audio_file.path);
            audio_file
        }
        Err(e) => {
            log::error!("❌ Erreur d'analyse : {}", e);
            AudioFile::default()
        }
    }
}

#[tauri::command]
pub async fn open_files(directory: String) -> Vec<AudioFile> {
    let dir_path = Path::new(&directory);

    // 优先检查是否是 CD 整轨唱片目录（包含 .fpl 或 .cue 索引）
    if let Some(cd) = crate::helper::fpl::discover_cd(dir_path) {
        log::info!("💿 识别到整轨 CD: {} ({} 首分轨)", cd.album_title, cd.tracks.len());
        let mut audio_files = Vec::new();
        let cover_image = cd.cover.as_ref().and_then(|c| {
            crate::helper::library::thumbnail_helper::cover_data_url(c)
                .map(crate::entity::audio::audio_tags::AttachedImage::cover)
        });

        for t in cd.tracks {
            let dur = t.duration() as f32;
            let ext = t.audio_file.extension().and_then(|s| s.to_str());
            let fmt = crate::service::external_server::sync_service::audio_format(ext);
            let mut af = AudioFile::default();
            af.path = t.subtrack_path;
            af.audio_format = fmt;
            af.duration = dur;
            af.tags.title = Some(t.title);
            af.tags.artist = Some(t.artist);
            af.tags.album = Some(t.album);
            af.tags.track_number = Some(t.track_number as u16);
            if let Some(ref img) = cover_image {
                af.tags.attached_images.push(img.clone());
            }
            audio_files.push(af);
        }
        return audio_files;
    }

    let mut files: Vec<PathBuf> = Vec::new();
    let mut audio_files: Vec<AudioFile> = Vec::new();

    let _ = read_dir_deep(&directory, &mut files);

    for file in files {
        let result_audio_file: Result<AudioFile, Box<dyn Error>> =
            AudioAnalyser::analyse_audio_file(&file);

        match result_audio_file {
            Ok(audio_file) => {
                log::debug!("✅ Analyse réussie : {}", audio_file.path);
                audio_files.push(audio_file)
            }
            Err(e) => {
                log::error!("❌ Erreur d'analyse : {}", e);
            }
        }
    }

    // Ordre de l'album : dossier, disque, piste. `read_dir` n'a pas d'ordre garanti (APFS).
    audio_files.sort_by(|a, b| {
        let key = |f: &AudioFile| {
            let parent = std::path::Path::new(&f.path).parent().map(|p| p.to_path_buf());
            (parent, f.tags.disc_number.unwrap_or(1), f.tags.track_number.unwrap_or(u16::MAX), f.path.clone())
        };
        key(a).cmp(&key(b))
    });

    audio_files
}

#[tauri::command]
pub async fn play_file(app_handle: AppHandle, path: String) {
    let path_file = PathBuf::from(path);
    log::debug!("File selected {:?}", path_file);
    let request = PLAY_REQUEST.fetch_add(1, Ordering::SeqCst) + 1;
    // Épisode : téléchargement lancé d'abord ; un lecteur réseau attend le fichier complet.
    let whole = playback::target() == playback::Target::Upnp;
    let pool = app_handle.state::<AppState>().pool.clone();
    if let Err(e) = podcast_service::prepare(&pool, &path_file, whole).await {
        log::warn!("🎙️  Épisode illisible : {e}");
        let _ = app_handle.emit("playback-preparing", false);
        let _ = app_handle.emit("podcast-error", e);
        return;
    }
    // Morceau d'un serveur : pris dans le cache ou téléchargé pendant l'écoute.
    crate::core::subsonic::stream::play_only(&path_file);
    let wait = if whole { track_service::Wait::Whole } else { track_service::Wait::Start };
    if let Err(e) = track_service::prepare(&pool, &path_file, wait).await {
        // Un autre morceau a été lancé entre-temps : son échec (souvent une annulation) ne compte plus.
        if PLAY_REQUEST.load(Ordering::SeqCst) != request {
            return;
        }
        log::warn!("☁️  Morceau distant illisible : {e}");
        let _ = app_handle.emit("playback-preparing", false);
        let _ = app_handle.emit("server-play-error", e);
        return;
    }
    if PLAY_REQUEST.load(Ordering::SeqCst) != request {
        return;
    }
    // Morceau d'un serveur : il apprend ce qui joue (« en cours » de ses autres clients).
    let state = app_handle.state::<AppState>();
    crate::commands::playlist::playlist_command::send_feedback(&state, path_file.to_string_lossy().into_owned(), crate::service::external_server::feedback_service::Feedback::NowPlaying);
    // Vitesse : celle de l'émission pour un épisode (en sortie partagée), normale sinon ou vers un lecteur réseau.
    let speed = if whole { None } else { podcast_service::speed_for(&pool, &path_file).await };
    crate::core::audio_player::output::set_shared_only(speed.is_some());
    crate::core::audio_player::time_stretch::set_speed(speed.unwrap_or(1.0));
    playback::play(app_handle, path_file).await;
}

/// Empêche la mise en veille automatique tant que la musique joue (l'écran peut s'éteindre).
#[tauri::command]
pub fn set_sleep_blocked(bloquer: bool) {
    crate::core::system_sleep::set_blocked(bloquer);
}

#[tauri::command]
pub async fn pause_play() {
    log::debug!("Demande de pause");
    playback::toggle_pause().await;
}

#[tauri::command]
pub async fn stop_play() {
    playback::stop().await;
}

#[tauri::command]
pub async fn get_progress() -> (f64, f64) {
    playback::progress()
}

#[tauri::command]
pub async fn seek_to(position: f64) {
    playback::seek(position).await;
}
