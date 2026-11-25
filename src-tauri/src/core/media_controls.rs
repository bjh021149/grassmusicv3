//! Intégration System Media Transport Controls (SMTC) via `souvlaki`.
//!
//! Expose le morceau en cours à l'OS pour qu'il apparaisse :
//! - Windows : barre des tâches volume flyout + écran de verrouillage + touches média clavier
//! - macOS : Now Playing widget + Control Center + touches média
//! - Linux : MPRIS (KDE Plasma "Now Playing", GNOME, Hyprland widgets, etc.)
//!
//! L'utilisateur peut désactiver tout ça via Réglages → SMTC pour les rares cas
//! où ça pose souci (Linux sans D-Bus, Windows N sans Media Pack, etc.).
//!
//! Le module est lazy : tant que `init()` n'a pas été appelé, aucun objet
//! souvlaki n'est créé → coût zéro pour les utilisateurs qui désactivent.
//!
//! Petit serveur HTTP local pour servir les covers : Windows SMTC en contexte
//! unpackaged (dev + Tauri release non-MSIX-Store) refuse les `file://` URIs
//! (HRESULT 0x800700A1, faute de capability `internetClient`). On bind un
//! `axum` sur `127.0.0.1:0` (port random) qui sert le dossier `covers/`, et
//! on passe à souvlaki une URL `http://127.0.0.1:port/cover/...`. SMTC accepte
//! les http(s) sans capability spéciale. Le port se libère au shutdown.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use axum::Router;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
};
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;
use tower_http::services::ServeDir;

/// Slot global pour `MediaControls`. `OnceLock<Mutex<Option<_>>>` permet :
/// - une seule initialisation du Mutex (jamais détruit)
/// - mais le contenu (Option) peut osciller entre Some/None à chaque
///   enable / disable depuis les réglages
fn slot() -> &'static Mutex<Option<MediaControls>> {
    static CONTROLS: OnceLock<Mutex<Option<MediaControls>>> = OnceLock::new();
    CONTROLS.get_or_init(|| Mutex::new(None))
}

/// État du serveur HTTP local pour les covers. Set au boot par `init`,
/// take au shutdown (envoie le signal au `with_graceful_shutdown` d'axum).
struct CoverHttp {
    /// `http://127.0.0.1:PORT/cover` — base URL pour construire les URLs cover.
    base_url: String,
    /// Dossier `covers/` (AppData) — pour calculer le chemin relatif depuis
    /// un chemin absolu et le mapper sur l'URL.
    covers_dir: PathBuf,
    /// Signal qui clôt le `axum::serve.with_graceful_shutdown`.
    shutdown: oneshot::Sender<()>,
}

fn http_slot() -> &'static Mutex<Option<CoverHttp>> {
    static HTTP: OnceLock<Mutex<Option<CoverHttp>>> = OnceLock::new();
    HTTP.get_or_init(|| Mutex::new(None))
}

/// Initialise SMTC. Idempotent : ne refait rien si déjà actif.
/// Sur Windows le HWND de la fenêtre principale est requis (souvlaki utilise
/// l'API WinRT `SystemMediaTransportControls` qui s'attache à une fenêtre).
pub fn init(app: &AppHandle) -> Result<(), String> {
    let mut guard = slot().lock().map_err(|e| format!("smtc lock: {}", e))?;
    if guard.is_some() {
        return Ok(()); // déjà initialisé
    }

    // ─── SetCurrentProcessExplicitAppUserModelID (Windows) ───
    #[cfg(target_os = "windows")]
    unsafe {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        extern "system" {
            fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> windows::core::HRESULT;
        }
        let aumid: Vec<u16> = OsStr::new("com.grassmusic.player")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let _ = SetCurrentProcessExplicitAppUserModelID(aumid.as_ptr());
        log::info!("🎛️  SetCurrentProcessExplicitAppUserModelID set to com.grassmusic.player");
    }

    // ─── HWND fenêtre principale (Windows) ───
    #[cfg(target_os = "windows")]
    let hwnd: Option<*mut std::os::raw::c_void> = {
        let win = app
            .get_webview_window("main")
            .or_else(|| app.webview_windows().values().next().cloned())
            .ok_or_else(|| "main window introuvable".to_string())?;
        let raw = win.hwnd().map_err(|e| format!("hwnd: {}", e))?;
        Some(raw.0 as *mut std::os::raw::c_void)
    };
    #[cfg(not(target_os = "windows"))]
    let hwnd: Option<*mut std::os::raw::c_void> = None;

    let config = PlatformConfig {
        dbus_name: "grassmusic",
        display_name: "GrassMusic",
        hwnd,
    };

    let mut controls =
        MediaControls::new(config).map_err(|e| format!("MediaControls::new: {:?}", e))?;

    // Callbacks OS → frontend. Les touches média et clics dans la barre des
    // tâches arrivent ici et sont relayés au frontend via l'event tauri
    // "smtc-command" que le playerService écoute pour appeler les bonnes
    // fonctions (handleTogglePlay, nextTrack, etc.).
    let app_for_cb = app.clone();
    controls
        .attach(move |event: MediaControlEvent| {
            let cmd: &str = match event {
                MediaControlEvent::Play => "play",
                MediaControlEvent::Pause => "pause",
                MediaControlEvent::Toggle => "toggle",
                MediaControlEvent::Next => "next",
                MediaControlEvent::Previous => "previous",
                MediaControlEvent::Stop => "stop",
                MediaControlEvent::Quit => "quit",
                MediaControlEvent::Raise => "raise",
                MediaControlEvent::SeekBy(_, _)
                | MediaControlEvent::Seek(_)
                | MediaControlEvent::SetPosition(_)
                | MediaControlEvent::SetVolume(_)
                | MediaControlEvent::OpenUri(_) => return,
            };
            let _ = app_for_cb.emit("smtc-command", cmd);
        })
        .map_err(|e| format!("smtc attach: {:?}", e))?;

    // ─── Serveur HTTP local pour servir les covers ───
    // Best-effort : si le bind échoue, on continue sans cover (l'OS affichera
    // l'icône de l'app à la place). Le SMTC marche quand même.
    if let Err(e) = start_cover_http_server(app) {
        log::warn!("smtc: cover HTTP server failed: {} — covers désactivées", e);
    }

    log::info!("🎛️  SMTC activé (System Media Transport Controls)");
    *guard = Some(controls);
    Ok(())
}

/// Détruit l'instance SMTC. Idempotent.
/// Drop de l'objet → souvlaki désinscrit l'app de SMTC/MPRIS proprement.
pub fn shutdown() {
    // Arrête le serveur HTTP cover si actif.
    if let Ok(mut g) = http_slot().lock() {
        if let Some(http) = g.take() {
            let _ = http.shutdown.send(());
        }
    }

    if let Ok(mut guard) = slot().lock() {
        if guard.take().is_some() {
            log::info!("🎛️  SMTC désactivé");
        }
    }
}

/// Met à jour les métadonnées du morceau affichées par l'OS.
/// `cover_url` doit être une URL absolue (`http://127.0.0.1:port/cover/...`
/// ou `https://...`).
pub fn set_metadata(
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
    cover_url: Option<&str>,
    duration_secs: Option<f64>,
) {
    log::info!("🎛️ smtc set_metadata: title='{}', artist={:?}, album={:?}, cover={:?}, duration={:?}", title, artist, album, cover_url, duration_secs);
    if let Ok(mut guard) = slot().lock() {
        if let Some(c) = guard.as_mut() {
            let meta = MediaMetadata {
                title: Some(title),
                album,
                artist,
                cover_url,
                duration: duration_secs
                    .filter(|d| d.is_finite() && *d > 0.0)
                    .map(Duration::from_secs_f64),
            };
            if let Err(e) = c.set_metadata(meta) {
                log::warn!("smtc set_metadata error: {:?}", e);
            }
        } else {
            log::warn!("smtc set_metadata: slot is None (SMTC not initialized)");
        }
    }
}

/// Met à jour l'état de lecture (joue / pause / arrêté) + position courante.
pub fn set_playback(state: PlaybackState, position_secs: Option<f64>) {
    log::info!("🎛️ smtc set_playback: state={:?}, position={:?}", state, position_secs);
    if let Ok(mut guard) = slot().lock() {
        if let Some(c) = guard.as_mut() {
            let progress = position_secs
                .filter(|p| p.is_finite() && *p >= 0.0)
                .map(|p| MediaPosition(Duration::from_secs_f64(p)));
            let playback = match state {
                PlaybackState::Playing => MediaPlayback::Playing { progress },
                PlaybackState::Paused => MediaPlayback::Paused { progress },
                PlaybackState::Stopped => MediaPlayback::Stopped,
            };
            if let Err(e) = c.set_playback(playback) {
                log::warn!("smtc set_playback error: {:?}", e);
            }
        }
    }
}

/// État de lecture côté OS — décorrélé de l'enum `PlayerStatus` du frontend
/// pour ne pas coupler les deux.
#[derive(Debug, Clone, Copy)]
pub enum PlaybackState {
    Playing,
    Paused,
    Stopped,
}

/// Vrai ssi SMTC est actuellement initialisé.
pub fn is_active() -> bool {
    slot().lock().ok().map(|g| g.is_some()).unwrap_or(false)
}

/// Convertit un chemin fichier absolu en URL HTTP locale servie par notre
/// petit serveur (`http://127.0.0.1:port/cover/<relative>`). Retourne `None`
/// si :
/// - le serveur HTTP n'est pas démarré (SMTC désactivé)
/// - le chemin n'est pas sous le dossier `covers/`
/// - le chemin est vide / invalide
pub fn cover_url_for_path(file_path: &str) -> Option<String> {
    resolve_cover_url(file_path)
}

fn strip_covers_prefix(file_path: &Path, covers_dir: &Path) -> Option<PathBuf> {
    if let Ok(rel) = file_path.strip_prefix(covers_dir) {
        return Some(rel.to_path_buf());
    }
    if let (Ok(c_p), Ok(c_c)) = (file_path.canonicalize(), covers_dir.canonicalize()) {
        if let Ok(rel) = c_p.strip_prefix(&c_c) {
            return Some(rel.to_path_buf());
        }
    }
    #[cfg(target_os = "windows")]
    {
        let p_str = file_path.to_string_lossy().replace('/', "\\").to_lowercase();
        let c_str = covers_dir.to_string_lossy().replace('/', "\\").to_lowercase();
        let c_str_with_slash = if c_str.ends_with('\\') { c_str } else { format!("{}\\", c_str) };
        if p_str.starts_with(&c_str_with_slash) {
            let rel_str = &file_path.to_string_lossy()[c_str_with_slash.len()..];
            return Some(PathBuf::from(rel_str));
        }
    }
    None
}

/// Traite et convertit n'importe quelle entrée cover en URL HTTP locale utilisable par SMTC.
/// Supporte :
/// - URLs distantes (`http://`, `https://`) : retournées telles quelles.
/// - Data URIs (`data:image/...;base64,...`) : décodées en binaire et mises en cache dans AppData/covers/smtc/<hash>.<ext>.
/// - Chemins fichiers locaux :
///   * Si déjà sous `covers/` : URL relative directe `/cover/...`.
///   * Si hors `covers/` : copié/mis en cache dans `covers/smtc/<hash>.<ext>`.
///   * URI asset (`asset://...` ou `http://asset.localhost/...`) : décodé puis traité comme chemin fichier.
pub fn resolve_cover_url(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }

    // 1. URLs distantes (HTTP / HTTPS)
    if input.starts_with("https://") {
        return Some(input.to_string());
    }
    if input.starts_with("http://") {
        if !input.starts_with("http://127.0.0.1") && !input.starts_with("http://localhost") {
            return Some(format!("https://{}", &input["http://".len()..]));
        }
        return Some(input.to_string());
    }

    let guard = http_slot().lock().ok()?;
    let http = guard.as_ref()?;
    let covers_dir = &http.covers_dir;
    let smtc_cache_dir = covers_dir.join("smtc");

    // 2. Data URI base64 (images intégrées dans les tags MP3 / FLAC)
    if input.starts_with("data:image/") {
        if let Some(comma_pos) = input.find(',') {
            let header = &input[..comma_pos];
            let b64_data = &input[comma_pos + 1..];

            let ext = if header.contains("image/png") {
                "png"
            } else if header.contains("image/webp") {
                "webp"
            } else {
                "jpg"
            };

            use base64::Engine;
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64_data.trim()) {
                if !bytes.is_empty() {
                    let hash = format!("{:x}", md5::compute(&bytes));
                    let file_name = format!("{}.{}", hash, ext);
                    let target_path = smtc_cache_dir.join(&file_name);

                    let _ = std::fs::create_dir_all(&smtc_cache_dir);
                    if !target_path.exists() {
                        let _ = std::fs::write(&target_path, &bytes);
                    }
                    #[cfg(target_os = "windows")]
                    return Some(format!("file://{}", target_path.to_string_lossy().replace('/', "\\")));
                    #[cfg(not(target_os = "windows"))]
                    return Some(format!("{}/smtc/{}", http.base_url, file_name));
                }
            }
        }
        return None;
    }

    // 3. Asset URIs ou file URIs
    let file_path_str = if let Some(rest) = input.strip_prefix("asset://localhost/") {
        urlencoding::decode(rest).map(|c| c.into_owned()).unwrap_or_else(|_| rest.to_string())
    } else if let Some(rest) = input.strip_prefix("http://asset.localhost/") {
        urlencoding::decode(rest).map(|c| c.into_owned()).unwrap_or_else(|_| rest.to_string())
    } else if let Some(rest) = input.strip_prefix("file:///") {
        urlencoding::decode(rest).map(|c| c.into_owned()).unwrap_or_else(|_| rest.to_string())
    } else if let Some(rest) = input.strip_prefix("file://") {
        urlencoding::decode(rest).map(|c| c.into_owned()).unwrap_or_else(|_| rest.to_string())
    } else {
        input.to_string()
    };

    let p = Path::new(&file_path_str);

    // 4. Si c'est un fichier image existant sur disque
    if p.is_file() {
        #[cfg(target_os = "windows")]
        return Some(format!("file://{}", p.to_string_lossy().replace('/', "\\")));
        
        #[cfg(not(target_os = "windows"))]
        {
            if let Some(rel) = strip_covers_prefix(p, covers_dir) {
                let url_path: String = rel
                    .components()
                    .filter_map(|c| c.as_os_str().to_str())
                    .map(|s| urlencoding::encode(s).to_string())
                    .collect::<Vec<_>>()
                    .join("/");
                if !url_path.is_empty() {
                    return Some(format!("{}/{}", http.base_url, url_path));
                }
            }
            if let Ok(bytes) = std::fs::read(p) {
                if !bytes.is_empty() {
                    let hash = format!("{:x}", md5::compute(&bytes));
                    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("jpg").to_lowercase();
                    let file_name = format!("{}.{}", hash, ext);
                    let target_path = smtc_cache_dir.join(&file_name);
                    let _ = std::fs::create_dir_all(&smtc_cache_dir);
                    if !target_path.exists() {
                        let _ = std::fs::write(&target_path, &bytes);
                    }
                    return Some(format!("{}/smtc/{}", http.base_url, file_name));
                }
            }
        }
    }

    // 5. Si le chemin est relatif sous covers_dir (ex: "albums/1x/abc.jpg" ou "/covers/albums/...")
    let clean_rel = file_path_str.trim_start_matches('/').trim_start_matches('\\').trim_start_matches("covers/").trim_start_matches("covers\\");
    let rel_cover = covers_dir.join(clean_rel);
    if rel_cover.is_file() {
        #[cfg(target_os = "windows")]
        return Some(format!("file://{}", rel_cover.to_string_lossy().replace('/', "\\")));
        #[cfg(not(target_os = "windows"))]
        return Some(format!("{}/{}", http.base_url, clean_rel.replace('\\', "/")));
    }

    None
}

/// Bind un listener TCP sur `127.0.0.1:0` (port assigné par l'OS), spawn un
/// `axum::serve` en background qui sert `covers/` à `/cover/...`, et stocke
/// la base URL + le sender de shutdown dans `http_slot()`.
fn start_cover_http_server(app: &AppHandle) -> Result<(), String> {
    {
        let g = http_slot().lock().map_err(|e| format!("http lock: {}", e))?;
        if g.is_some() {
            return Ok(()); // déjà démarré (toggle SMTC off/on sans drop complet)
        }
    }

    let covers_dir = app
        .path()
        .resolve("covers", BaseDirectory::AppData)
        .map_err(|e| format!("resolve covers dir: {}", e))?;

    // S'assure que le dossier existe — sinon ServeDir échouera silencieusement
    // sur toutes les requêtes.
    std::fs::create_dir_all(&covers_dir)
        .map_err(|e| format!("create covers dir: {}", e))?;

    // Bind sync pour récupérer le port AVANT de retourner.
    let std_listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("bind: {}", e))?;
    let port = std_listener
        .local_addr()
        .map_err(|e| format!("local_addr: {}", e))?
        .port();
    std_listener
        .set_nonblocking(true)
        .map_err(|e| format!("set_nonblocking: {}", e))?;

    let base_url = format!("http://127.0.0.1:{}/cover", port);
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

    // Persist state pour les lookups + shutdown.
    {
        let mut g = http_slot().lock().map_err(|e| format!("http lock: {}", e))?;
        *g = Some(CoverHttp {
            base_url: base_url.clone(),
            covers_dir: covers_dir.clone(),
            shutdown: shutdown_tx,
        });
    }

    // Spawn la boucle d'écoute. ServeDir gère les MIME types + range requests
    // automatiquement, parfait pour des images.
    tauri::async_runtime::spawn(async move {
        let listener = match tokio::net::TcpListener::from_std(std_listener) {
            Ok(l) => l,
            Err(e) => {
                log::error!("smtc cover http: from_std failed: {}", e);
                return;
            }
        };
        let app = Router::new().nest_service("/cover", ServeDir::new(&covers_dir));
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await;
        log::debug!("smtc cover http: serveur arrêté");
    });

    log::info!("🌐 SMTC cover server : http://127.0.0.1:{}/cover", port);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_cover_url_remote_and_empty() {
        assert_eq!(resolve_cover_url(""), None);
        assert_eq!(resolve_cover_url("   "), None);
        assert_eq!(
            resolve_cover_url("https://p1.music.126.net/test.jpg"),
            Some("https://p1.music.126.net/test.jpg".to_string())
        );
        assert_eq!(
            resolve_cover_url("http://p1.music.126.net/test.jpg"),
            Some("https://p1.music.126.net/test.jpg".to_string())
        );
        assert_eq!(
            resolve_cover_url("http://localhost:8080/album.png"),
            Some("http://localhost:8080/album.png".to_string())
        );
    }

    #[test]
    fn test_resolve_cover_url_data_uri_and_files() {
        let temp_dir = std::env::temp_dir().join(format!("smtc_test_{}", std::process::id()));
        let covers_dir = temp_dir.join("covers");
        let _ = std::fs::create_dir_all(&covers_dir);

        let (tx, _rx) = oneshot::channel();
        {
            let mut g = http_slot().lock().unwrap();
            *g = Some(CoverHttp {
                base_url: "http://127.0.0.1:12345/cover".to_string(),
                covers_dir: covers_dir.clone(),
                shutdown: tx,
            });
        }

        // 1x1 transparent PNG data URI
        let data_uri = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let resolved = resolve_cover_url(data_uri);
        assert!(resolved.is_some());
        let url = resolved.unwrap();
        #[cfg(target_os = "windows")]
        assert!(url.starts_with("file://"));
        #[cfg(not(target_os = "windows"))]
        assert!(url.starts_with("http://127.0.0.1:12345/cover/smtc/"));
        assert!(url.ends_with(".png"));

        // File inside covers_dir
        let inner_file = covers_dir.join("test_inner.jpg");
        std::fs::write(&inner_file, b"test_image_bytes").unwrap();
        let resolved_inner = resolve_cover_url(&inner_file.to_string_lossy());
        #[cfg(target_os = "windows")]
        assert_eq!(
            resolved_inner,
            Some(format!("file://{}", inner_file.to_string_lossy().replace('/', "\\")))
        );
        #[cfg(not(target_os = "windows"))]
        assert_eq!(
            resolved_inner,
            Some("http://127.0.0.1:12345/cover/test_inner.jpg".to_string())
        );

        // File outside covers_dir
        let outer_file = temp_dir.join("test_outer.jpg");
        std::fs::write(&outer_file, b"outer_cover_content").unwrap();
        let resolved_outer = resolve_cover_url(&outer_file.to_string_lossy());
        assert!(resolved_outer.is_some());
        let outer_url = resolved_outer.unwrap();
        #[cfg(target_os = "windows")]
        assert!(outer_url.starts_with("file://"));
        #[cfg(not(target_os = "windows"))]
        assert!(outer_url.starts_with("http://127.0.0.1:12345/cover/smtc/"));
        assert!(outer_url.ends_with(".jpg"));

        // Clean up
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
