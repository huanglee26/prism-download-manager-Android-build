//! Prism on Android (first stage of the port).
//!
//! The same `prism-core` and React UI as the desktop app, in one full-screen window. The
//! desktop-only parts (tray, extra windows, browser native-messaging host, autostart, updater,
//! clipboard monitor) are left out. Only the commands the main list needs are wired up here;
//! the UI's other commands fail with "command not found" until they are ported.

use prism_core::events::{CaptureInfo, CaptureSource};
use prism_core::manager::{Bootstrap, CaptureDecision, Core, CoreOptions, ItemDetails, NewItem};
use prism_core::model::DownloadItem;
use prism_core::settings::Settings;
use serde::Deserialize;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager, State};

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[tauri::mobile_entry_point]
pub fn run() {
    let _ = tracing_subscriber::fmt().with_ansi(false).try_init();
    tracing::info!("Prism {} starting (Android)", prism_core::APP_VERSION);

    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let data_dir = handle
                .path()
                .app_data_dir()
                .map_err(|e| format!("no app data folder: {e}"))?;
            std::fs::create_dir_all(&data_dir)?;
            // prism-core finds its database, logs and tools through this variable. Set before
            // the core starts any thread that reads it.
            // SAFETY: nothing else reads or writes the environment at this point.
            unsafe { std::env::set_var(prism_core::paths::DATA_DIR_ENV, &data_dir) };

            let opts = CoreOptions {
                data_dir,
                // No browser extension on Android, and no clipboard backend.
                ipc: false,
                clipboard: false,
            };
            let core = tauri::async_runtime::block_on(Core::start(opts))
                .map_err(|e| format!("Prism failed to start: {e:#}"))?;
            fix_download_folder(&handle, &core);
            app.manage(core.clone());
            spawn_event_forwarder(handle, core);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            update_settings,
            add_url,
            get_capture,
            confirm_capture,
            cancel_capture,
            start_items,
            pause_items,
            pause_all,
            resume_all,
            delete_items,
            item_details,
            main_window_starts_visible,
            native_material,
            app_run_id,
            data_dir,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Prism");
}

/// The desktop default (`~/Downloads`) doesn't exist on Android: use the phone's Download
/// folder (Download/Prism), or Prism's own storage when that can't be created.
fn fix_download_folder(app: &AppHandle, core: &Core) {
    let current = core.settings().downloads.default_dir;
    if current.is_absolute() && std::fs::create_dir_all(&current).is_ok() {
        return;
    }
    let public = app.path().download_dir().ok().map(|d| d.join("Prism"));
    let private = app.path().app_data_dir().ok().map(|d| d.join("Downloads"));
    let Some(dir) = [public, private]
        .into_iter()
        .flatten()
        .find(|d| std::fs::create_dir_all(d).is_ok())
    else {
        tracing::warn!("no writable download folder found");
        return;
    };
    tracing::info!(dir = %dir.display(), "download folder");
    let patch = serde_json::json!({ "downloads": { "defaultDir": dir } });
    if let Err(e) = core.update_settings(&patch) {
        tracing::warn!("could not set the download folder: {e:#}");
    }
}

/// Core events go to the UI as the `core` event, as on desktop.
fn spawn_event_forwarder(app: AppHandle, core: Core) {
    let mut rx = core.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(event) => {
                    let _ = app.emit("core", &event);
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!("the UI missed {n} events; sending it the list again");
                    let items = core.bootstrap().items;
                    let _ = app.emit("core", &prism_core::events::CoreEvent::ItemsAdded(items));
                }
                Err(_) => break,
            }
        }
    });
}

// ----- commands (same names and arguments as app/src-tauri/src/commands.rs) ----------------

#[tauri::command]
async fn bootstrap(core: State<'_, Core>) -> CmdResult<Bootstrap> {
    Ok(core.bootstrap())
}

#[tauri::command]
async fn update_settings(core: State<'_, Core>, patch: serde_json::Value) -> CmdResult<Settings> {
    core.update_settings(&patch).map_err(err)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddUrlArgs {
    url: String,
    referer: Option<String>,
    username: Option<String>,
    password: Option<String>,
    file_name: Option<String>,
}

#[tauri::command]
async fn add_url(core: State<'_, Core>, args: AddUrlArgs) -> CmdResult<CaptureInfo> {
    let url = args.url.trim().to_string();
    if url.is_empty() {
        return Err("Enter an address".into());
    }
    if !(url.contains("://") || url.starts_with("magnet:")) {
        return Err("The address must start with http://, https://, ftp:// or magnet:".into());
    }
    let n = NewItem {
        url,
        referer: args.referer,
        username: args.username.filter(|u| !u.is_empty()),
        password: args.password,
        file_name: args.file_name.filter(|f| !f.is_empty()),
        ..Default::default()
    };
    Ok(core.capture(n, CaptureSource::Manual))
}

#[tauri::command]
async fn get_capture(core: State<'_, Core>, id: String) -> CmdResult<Option<CaptureInfo>> {
    Ok(core.pending_capture(&id))
}

#[tauri::command]
async fn confirm_capture(
    core: State<'_, Core>,
    decision: CaptureDecision,
) -> CmdResult<DownloadItem> {
    core.confirm_capture(decision).map_err(err)
}

#[tauri::command]
async fn cancel_capture(core: State<'_, Core>, id: String) -> CmdResult<()> {
    core.cancel_capture(&id);
    Ok(())
}

#[tauri::command]
async fn start_items(core: State<'_, Core>, ids: Vec<String>) -> CmdResult<()> {
    core.start_items(&ids);
    Ok(())
}

#[tauri::command]
async fn pause_items(core: State<'_, Core>, ids: Vec<String>) -> CmdResult<()> {
    core.pause_items(&ids);
    Ok(())
}

#[tauri::command]
async fn pause_all(core: State<'_, Core>) -> CmdResult<()> {
    core.pause_all();
    Ok(())
}

#[tauri::command]
async fn resume_all(core: State<'_, Core>) -> CmdResult<()> {
    core.resume_all();
    Ok(())
}

#[tauri::command]
async fn delete_items(
    core: State<'_, Core>,
    ids: Vec<String>,
    delete_files: bool,
    permanent: bool,
) -> CmdResult<()> {
    core.delete_items(&ids, delete_files, permanent)
        .await
        .map_err(err)
}

#[tauri::command]
async fn item_details(core: State<'_, Core>, id: String) -> CmdResult<Option<ItemDetails>> {
    Ok(core.item_details(&id))
}

/// The one window is always shown on Android.
#[tauri::command]
async fn main_window_starts_visible() -> CmdResult<bool> {
    Ok(true)
}

/// No Mica / vibrancy on Android: the UI draws its own background.
#[tauri::command]
fn native_material() -> bool {
    false
}

#[tauri::command]
fn app_run_id() -> u64 {
    static RUN: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *RUN.get_or_init(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(1)
    })
}

#[tauri::command]
async fn data_dir(core: State<'_, Core>) -> CmdResult<PathBuf> {
    Ok(core.data_dir().to_path_buf())
}
