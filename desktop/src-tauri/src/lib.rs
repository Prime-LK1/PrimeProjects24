//! PrimeProjects24 desktop shell: system tray, start with the computer,
//! single instance, native notifications, file downloads and unread badge.
//! The screens themselves are in `../ui` (plain HTML/CSS/JS, no build step).

use futures_util::StreamExt;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{
    ipc::Channel,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, UserAttentionType, WindowEvent,
};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_opener::OpenerExt;
use tokio::io::AsyncWriteExt;

const TRAY_ID: &str = "main-tray";

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

// ---------- start with the computer ----------
// The app's own setting (autostart.json in the app's config folder) is the source of truth.
// It is ON by default. On every launch the system entry (Windows registry "Run" key,
// macOS LaunchAgent, Linux ~/.config/autostart) is written again for the program's
// current location, so it keeps working after updates, a moved install or a new
// AppImage file name. Turning it off in Settings removes the entry and is remembered.

fn autostart_pref_file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("autostart.json"))
}

fn autostart_wanted(app: &AppHandle) -> bool {
    autostart_pref_file(app)
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("enabled").and_then(|e| e.as_bool()))
        .unwrap_or(true)
}

fn save_autostart_pref(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let f = autostart_pref_file(app).ok_or("no config folder")?;
    if let Some(dir) = f.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&f, serde_json::json!({ "enabled": enabled }).to_string()).map_err(|e| e.to_string())
}

fn apply_autostart(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let al = app.autolaunch();
    let res = if enabled {
        // drop any old entry first (it may point at an old location), then register this one
        let _ = al.disable();
        al.enable()
    } else {
        al.disable()
    };
    res.map_err(|e| format!("Couldn't change start-with-computer: {e}"))
}

/// Current state for the Settings switch.
#[tauri::command]
fn get_autostart(app: AppHandle) -> bool {
    autostart_wanted(&app) && app.autolaunch().is_enabled().unwrap_or(false)
}

/// Settings switch.
#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    apply_autostart(&app, enabled)?;
    save_autostart_pref(&app, enabled)?;
    Ok(enabled)
}

/// Picks `name`, or `name (2)`, `name (3)`… so existing downloads are never overwritten.
fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .expect("free file name")
}

fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("download");
    let cleaned: String = base
        .chars()
        .map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').to_string();
    if cleaned.is_empty() { "download".into() } else { cleaned }
}

/// Downloads the user asked to cancel (by download id).
#[derive(Default)]
struct CancelledDownloads(Mutex<HashSet<String>>);

/// Progress message sent to the UI while a download runs.
#[derive(Clone, serde::Serialize)]
struct DownloadProgress {
    received: u64,
    /// 0 when the server didn't say how big the file is
    total: u64,
}

/// Downloads a file from the server into the user's Downloads folder and
/// returns the saved path. Streams to disk, so 100 MB files are fine.
/// Progress goes to `on_progress` about ten times a second; `cancel_download(id)` stops it.
#[tauri::command]
async fn download_file(
    app: AppHandle,
    url: String,
    token: String,
    file_name: String,
    id: String,
    on_progress: Channel<DownloadProgress>,
) -> Result<String, String> {
    let dir = app.path().download_dir().map_err(|e| format!("No Downloads folder: {e}"))?;
    tokio::fs::create_dir_all(&dir).await.map_err(|e| e.to_string())?;
    let resp = reqwest::Client::new()
        .get(&url)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| format!("Could not reach the server: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        return Err(body["message"].as_str().map(str::to_string).unwrap_or_else(|| format!("Download failed ({status})")));
    }
    let total = resp.content_length().unwrap_or(0);
    let path = unique_path(&dir, &safe_name(&file_name));
    let partial = path.with_extension("part-download");
    let mut file = tokio::fs::File::create(&partial).await.map_err(|e| e.to_string())?;
    let mut stream = resp.bytes_stream();
    let mut received: u64 = 0;
    let mut last_sent = Instant::now() - Duration::from_secs(1);
    let _ = on_progress.send(DownloadProgress { received, total });
    let result: Result<(), String> = async {
        while let Some(chunk) = stream.next().await {
            if app.state::<CancelledDownloads>().0.lock().unwrap().remove(&id) {
                return Err("cancelled".into());
            }
            let chunk = chunk.map_err(|e| format!("Download interrupted: {e}"))?;
            file.write_all(&chunk).await.map_err(|e| e.to_string())?;
            received += chunk.len() as u64;
            if last_sent.elapsed() >= Duration::from_millis(100) {
                last_sent = Instant::now();
                let _ = on_progress.send(DownloadProgress { received, total });
            }
        }
        file.flush().await.map_err(|e| e.to_string())
    }
    .await;
    drop(file);
    if let Err(e) = result {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(e);
    }
    let _ = on_progress.send(DownloadProgress { received, total: total.max(received) });
    tokio::fs::rename(&partial, &path).await.map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

/// Stops a running download (its partly written file is deleted).
#[tauri::command]
fn cancel_download(app: AppHandle, id: String) {
    app.state::<CancelledDownloads>().0.lock().unwrap().insert(id);
}

/// Opens a downloaded file with the default program.
#[tauri::command]
fn open_file(app: AppHandle, path: String) -> Result<(), String> {
    app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
}

/// Shows the file in Explorer / the file manager.
#[tauri::command]
fn show_in_folder(app: AppHandle, path: String) -> Result<(), String> {
    app.opener().reveal_item_in_dir(path).map_err(|e| e.to_string())
}

/// Updates the tray tooltip and window title with the unread count.
#[tauri::command]
fn set_unread(app: AppHandle, count: u32) {
    let label = if count == 0 { "PrimeProjects24".to_string() } else { format!("PrimeProjects24 ({count} unread)") };
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_tooltip(Some(&label));
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_title(&label);
    }
}

/// Flashes the taskbar button when something arrives while the window is in the background.
#[tauri::command]
fn request_attention(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        if !w.is_focused().unwrap_or(false) {
            let _ = w.request_user_attention(Some(UserAttentionType::Informational));
        }
    }
}

#[tauri::command]
fn show_window(app: AppHandle) {
    show_main(&app);
}

pub fn run() {
    let started_hidden = std::env::args().any(|a| a == "--minimized");

    tauri::Builder::default()
        .manage(CancelledDownloads::default())
        // Launching the app again just brings the running window forward.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--minimized"])))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            download_file,
            cancel_download,
            open_file,
            show_in_folder,
            set_unread,
            request_attention,
            show_window,
            get_autostart,
            set_autostart
        ])
        .setup(move |app| {
            let open = MenuItem::with_id(app, "open", "Open PrimeProjects24", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &quit])?;
            TrayIconBuilder::with_id(TRAY_ID)
                .icon(app.default_window_icon().cloned().expect("app icon"))
                .tooltip("PrimeProjects24")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_main(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        show_main(tray.app_handle());
                    }
                })
                .build(app)?;

            // Keep the start-with-computer entry in line with the setting (on by default).
            let handle = app.handle().clone();
            let wanted = autostart_wanted(&handle);
            if let Err(e) = apply_autostart(&handle, wanted) {
                eprintln!("{e}");
            }
            if autostart_pref_file(&handle).is_some_and(|f| !f.exists()) {
                let _ = save_autostart_pref(&handle, wanted);
            }

            // Started with the computer → open minimised on the taskbar/Dock (visible, out of the way);
            // otherwise show the window.
            show_main(app.handle());
            if started_hidden {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.minimize();
                }
            }
            Ok(())
        })
        // Closing the window keeps the app running in the tray, so notifications keep coming.
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building PrimeProjects24")
        .run(|_app, _event| {
            // macOS: clicking the Dock icon brings the window back after it was closed to the menu bar.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                show_main(_app);
            }
        });
}
