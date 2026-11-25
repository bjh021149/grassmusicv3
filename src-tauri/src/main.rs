// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]


#[tokio::main]
async fn main() {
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
    }

    grassmusic_lib::run().await
}

