//! 报告窗口创建前发生的致命错误 / Report fatal errors occurring BEFORE the window is created.
//!
//! # 解决的问题 / Problem Solved:
//! Windows 图形应用程序默认没有控制台。在创建窗口之前发生的 `panic!` 或 `expect` 会直接导致程序静默退出：
//! 没有消息提示，日志中也没有记录（panic 默认不经过 logger），用户只能看到“应用打不开了”。
//!
//! 本模块通过多通道输出错误信息：
//! 1. 写入日志文件以备事后排查
//! 2. 写入 stderr（从终端启动时可见）
//! 3. 弹出系统原生模态对话框（双击启动的用户可见）
//!
//! 支持根据系统语言自动进行 i18n 本地化显示（中文、英文、法文、德文、西班牙文、意大利文）。

/// 支持的致命错误语言区域 / Supported fatal error locales.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FatalLocale {
    Zh,
    En,
    Fr,
    De,
    Es,
    It,
}

/// 检测系统界面语言 / Detect system UI language.
pub fn detect_locale() -> FatalLocale {
    #[cfg(target_os = "windows")]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        let primary_lang = lang_id & 0x03ff;
        match primary_lang {
            0x04 => return FatalLocale::Zh,
            0x0c => return FatalLocale::Fr,
            0x07 => return FatalLocale::De,
            0x0a => return FatalLocale::Es,
            0x10 => return FatalLocale::It,
            0x09 => return FatalLocale::En,
            _ => {}
        }
    }

    // Unix 环境变量检查 / Check Unix environment variables
    for var in &["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            let lower = val.to_lowercase();
            if lower.starts_with("zh") {
                return FatalLocale::Zh;
            } else if lower.starts_with("fr") {
                return FatalLocale::Fr;
            } else if lower.starts_with("de") {
                return FatalLocale::De;
            } else if lower.starts_with("es") {
                return FatalLocale::Es;
            } else if lower.starts_with("it") {
                return FatalLocale::It;
            } else if lower.starts_with("en") {
                return FatalLocale::En;
            }
        }
    }

    // 默认首选中文 / Default to Chinese
    FatalLocale::Zh
}

/// 获取启动错误对话框标题 / Get startup error dialog title.
pub fn startup_error_title(locale: FatalLocale) -> &'static str {
    match locale {
        FatalLocale::Zh => "GrassMusic — 启动失败",
        FatalLocale::En => "GrassMusic — Failed to Start",
        FatalLocale::Fr => "GrassMusic — Impossible de démarrer",
        FatalLocale::De => "GrassMusic — Start fehlgeschlagen",
        FatalLocale::Es => "GrassMusic — Error al iniciar",
        FatalLocale::It => "GrassMusic — Impossibile avviare",
    }
}

/// 显示致命错误信息并退出程序 / Display fatal error across all available channels and exit.
pub fn fatal(title: &str, message: &str) -> ! {
    log::error!("{title} — {message}");
    eprintln!("\n{title}\n{message}\n");
    show_dialog(title, message);
    std::process::exit(1);
}

#[cfg(target_os = "windows")]
fn show_dialog(title: &str, message: &str) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    // 直接调用 Win32 MessageBoxW，避免为单个弹窗引入大型依赖
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, utype: u32) -> i32;
    }

    /// `MB_ICONERROR | MB_SETFOREGROUND`.
    const FLAGS: u32 = 0x0000_0010 | 0x0001_0000;

    let wide = |s: &str| -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    };

    let text = wide(message);
    let caption = wide(title);
    unsafe {
        MessageBoxW(0, text.as_ptr(), caption.as_ptr(), FLAGS);
    }
}

#[cfg(not(target_os = "windows"))]
fn show_dialog(_title: &str, _message: &str) {
    // macOS / Linux: 终端或桌面管理器会捕获 stderr 输出
}

/// 解析启动错误，返回本地化的标题和详细说明 / Explain startup error with localized title and message.
pub fn explain_startup_error(error: &sqlx::Error) -> (String, String) {
    let locale = detect_locale();
    explain_startup_error_localized(error, locale)
}

/// 指定区域语言解析启动错误 / Explain startup error for a specific locale.
pub fn explain_startup_error_localized(error: &sqlx::Error, locale: FatalLocale) -> (String, String) {
    let title = startup_error_title(locale).to_string();
    let message = explain_migration_localized(error, locale);
    (title, message)
}

/// 将数据库迁移或初始化错误转换为用户友好的说明文字（自动检测系统语言）
/// Translates a migration or database error into a helpful message (auto detects locale).
pub fn explain_migration(error: &sqlx::Error) -> String {
    let locale = detect_locale();
    explain_migration_localized(error, locale)
}

/// 将数据库迁移或初始化错误转换为特定语言的说明文字
/// Translates a migration or database error into a helpful message for a specific locale.
pub fn explain_migration_localized(error: &sqlx::Error, locale: FatalLocale) -> String {
    use sqlx::migrate::MigrateError;

    let detail = error.to_string();

    if let sqlx::Error::Migrate(inner) = error {
        match inner.as_ref() {
            MigrateError::VersionMissing(version) => {
                return match locale {
                    FatalLocale::Zh => format!(
                        "数据库已被更新版本的 GrassMusic 升级。\n\n\
                         当前版本无法识别这些变更，为防止数据损坏已拒绝打开数据库。\n\n\
                         请安装最新版本的 GrassMusic。\n\n\
                         详细信息：当前程序缺少迁移版本 {version}。"
                    ),
                    FatalLocale::En => format!(
                        "The database has been updated by a newer version of GrassMusic.\n\n\
                         This version does not recognize all changes and refuses to open it to prevent data corruption.\n\n\
                         Please install the latest version of GrassMusic.\n\n\
                         Details: Migration {version} is missing from this binary."
                    ),
                    FatalLocale::Fr => format!(
                        "La base de données a été mise à jour par une version plus récente de GrassMusic.\n\n\
                         Cette version-ci ne connaît pas toutes ses modifications et refuse de l'ouvrir, pour ne pas l'abîmer.\n\n\
                         Installez la dernière version de GrassMusic.\n\n\
                         Détail : migration {version} absente de ce binaire."
                    ),
                    FatalLocale::De => format!(
                        "Die Datenbank wurde von einer neueren Version von GrassMusic aktualisiert.\n\n\
                         Diese Version kennt nicht alle Änderungen und verweigert das Öffnen, um Beschädigungen zu vermeiden.\n\n\
                         Bitte installieren Sie die neueste Version von GrassMusic.\n\n\
                         Details: Migration {version} in dieser Binärdatei nicht vorhanden."
                    ),
                    FatalLocale::Es => format!(
                        "La base de datos fue actualizada por una versión más reciente de GrassMusic.\n\n\
                         Esta versión no reconoce todos los cambios y se niega a abrirla para evitar daños.\n\n\
                         Instale la última versión de GrassMusic.\n\n\
                         Detalle: migración {version} no presente en este binario."
                    ),
                    FatalLocale::It => format!(
                        "Il database è stato aggiornato da una versione più recente di GrassMusic.\n\n\
                         Questa versione non riconosce tutte le modifiche e rifiuta di aprirlo per evitare corruzioni.\n\n\
                         Installa l'ultima versione di GrassMusic.\n\n\
                         Dettaglio: migrazione {version} assente in questo binario."
                    ),
                };
            }
            MigrateError::VersionMismatch(version) => {
                return match locale {
                    FatalLocale::Zh => format!(
                        "已应用的数据库迁移在此后被修改。\n\n\
                         数据库结构与当前版本的 GrassMusic 描述不一致。\n\n\
                         详细信息：迁移版本 {version} 校验码不匹配。"
                    ),
                    FatalLocale::En => format!(
                        "An applied migration has been modified since it was run.\n\n\
                         The database schema no longer matches this version of GrassMusic.\n\n\
                         Details: Migration {version} checksum mismatch."
                    ),
                    FatalLocale::Fr => format!(
                        "Une migration déjà appliquée a été modifiée depuis.\n\n\
                         La base et cette version de GrassMusic ne décrivent plus le même schéma.\n\n\
                         Détail : migration {version}, empreinte différente."
                    ),
                    FatalLocale::De => format!(
                        "Eine bereits angewendete Migration wurde nachträglich geändert.\n\n\
                         Das Datenbankschema stimmt nicht mehr mit dieser Version von GrassMusic überein.\n\n\
                         Details: Migration {version}, Prüfsummenabweichung."
                    ),
                    FatalLocale::Es => format!(
                        "Una migración ya aplicada ha sido modificada posteriormente.\n\n\
                         El esquema de la base de datos ya no coincide con esta versión de GrassMusic.\n\n\
                         Detalle: migración {version}, suma de verificación no coincide."
                    ),
                    FatalLocale::It => format!(
                        "Una migrazione già applicata è stata modificata successivamente.\n\n\
                         Lo schema del database non corrisponde più a questa versione di GrassMusic.\n\n\
                         Dettaglio: migrazione {version}, checksum non corrispondente."
                    ),
                };
            }
            _ => {}
        }
    }

    match locale {
        FatalLocale::Zh => format!("无法初始化数据库。\n\n详细信息：{detail}"),
        FatalLocale::En => format!("Failed to initialize the database.\n\nDetails: {detail}"),
        FatalLocale::Fr => format!("Impossible de préparer la base de données.\n\nDétail : {detail}"),
        FatalLocale::De => format!("Datenbank konnte nicht initialisiert werden.\n\nDetails: {detail}"),
        FatalLocale::Es => format!("No se pudo preparar la base de datos.\n\nDetalle: {detail}"),
        FatalLocale::It => format!("Impossibile preparare il database.\n\nDettaglio: {detail}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn migrate_error(inner: sqlx::migrate::MigrateError) -> sqlx::Error {
        sqlx::Error::from(inner)
    }

    #[test]
    fn a_newer_database_says_what_to_do() {
        let error = migrate_error(sqlx::migrate::MigrateError::VersionMissing(202608170001));
        
        // French
        let msg_fr = explain_migration_localized(&error, FatalLocale::Fr);
        assert!(msg_fr.contains("version plus récente"));
        assert!(msg_fr.contains("Installez la dernière version"));
        assert!(msg_fr.contains("202608170001"));

        // Chinese
        let msg_zh = explain_migration_localized(&error, FatalLocale::Zh);
        assert!(msg_zh.contains("更新版本"));
        assert!(msg_zh.contains("请安装最新版本"));
        assert!(msg_zh.contains("202608170001"));

        // English
        let msg_en = explain_migration_localized(&error, FatalLocale::En);
        assert!(msg_en.contains("newer version"));
        assert!(msg_en.contains("Please install the latest version"));
        assert!(msg_en.contains("202608170001"));
    }

    #[test]
    fn a_modified_migration_is_told_apart() {
        let error = migrate_error(sqlx::migrate::MigrateError::VersionMismatch(202608170001));
        assert!(explain_migration_localized(&error, FatalLocale::Fr).contains("modifiée depuis"));
        assert!(explain_migration_localized(&error, FatalLocale::Zh).contains("校验码不匹配"));
        assert!(explain_migration_localized(&error, FatalLocale::En).contains("checksum mismatch"));
    }

    #[test]
    fn other_failures_stay_readable() {
        let error = sqlx::Error::PoolTimedOut;
        let msg_fr = explain_migration_localized(&error, FatalLocale::Fr);
        assert!(msg_fr.contains("Impossible de préparer la base"));
        assert!(msg_fr.len() > 30);

        let msg_zh = explain_migration_localized(&error, FatalLocale::Zh);
        assert!(msg_zh.contains("无法初始化数据库"));

        let msg_en = explain_migration_localized(&error, FatalLocale::En);
        assert!(msg_en.contains("Failed to initialize the database"));
    }

    #[test]
    fn startup_error_title_matches_locale() {
        assert_eq!(startup_error_title(FatalLocale::Zh), "GrassMusic — 启动失败");
        assert_eq!(startup_error_title(FatalLocale::En), "GrassMusic — Failed to Start");
        assert_eq!(startup_error_title(FatalLocale::Fr), "GrassMusic — Impossible de démarrer");
    }
}
