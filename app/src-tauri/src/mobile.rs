//! Prism on Android.
//!
//! The same `prism-core`, commands (`commands.rs`) and React UI as the desktop app, in a single
//! screen. Desktop windows become screens inside that one web view: where the desktop opens a
//! window, Android sends the UI an `android-navigate` event with the window's route. The parts
//! a phone can't have (tray, browser native-messaging host, autostart, updater, clipboard
//! monitor) are left out or answer with a short explanation.

use prism_core::events::CoreEvent;
use prism_core::manager::{Core, CoreOptions};
use prism_core::settings::Settings;
use std::sync::atomic::AtomicBool;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::commands;

/// Shown where the desktop app opens a file or its folder.
pub(crate) const ANDROID_FILES_HINT: &str = "Opening files from Prism isn’t available on Android yet. Open the Files app: Download › Prism.";

/// Android apps aren't started "in the background" by autostart.
pub(crate) static STARTED_IN_BACKGROUND: AtomicBool = AtomicBool::new(false);

/// Tray, autostart and window materials don't exist on Android.
pub(crate) fn apply_shell_settings(_app: &AppHandle, _settings: &Settings) {}

pub(crate) fn native_material_supported() -> bool {
    false
}

pub(crate) async fn quit(app: &AppHandle) {
    app.exit(0);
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
            spawn_event_forwarder(handle.clone(), core);
            // Android 13+ asks once before an app may show notifications.
            let h = handle.clone();
            std::thread::spawn(move || {
                let n = h.notification();
                if !matches!(
                    n.permission_state(),
                    Ok(tauri::plugin::PermissionState::Granted)
                ) {
                    let _ = n.request_permission();
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::update_settings,
            commands::toggle_speed_limiter,
            commands::add_url,
            commands::get_capture,
            commands::confirm_capture,
            commands::cancel_capture,
            commands::reprobe_capture,
            commands::zip_contents,
            commands::extract_zip_file,
            commands::cancel_zip_file,
            commands::batch_from_pattern,
            commands::batch_from_text,
            commands::get_batch,
            commands::confirm_batch,
            commands::cancel_batch,
            commands::get_video,
            commands::open_video_url,
            commands::probe_video,
            commands::confirm_video,
            commands::cancel_video,
            commands::add_stream,
            commands::inspect_torrent,
            commands::read_torrent_file,
            commands::add_torrent,
            commands::hf_context,
            commands::hf_repo,
            commands::hf_search,
            commands::hf_present,
            commands::hf_add,
            commands::media_inspect,
            commands::media_plan,
            commands::media_start,
            commands::media_cancel,
            commands::media_jobs,
            commands::media_clear,
            commands::open_tools,
            commands::open_file,
            commands::reveal_path,
            commands::start_items,
            commands::pause_items,
            commands::pause_all,
            commands::resume_all,
            commands::delete_items,
            commands::restore_items,
            commands::empty_trash,
            commands::remove_completed,
            commands::redownload,
            commands::update_item,
            commands::item_details,
            commands::open_item,
            commands::reveal_item,
            commands::start_file_drag,
            commands::open_path,
            commands::assign_to_queue,
            commands::move_in_queue,
            commands::upsert_queue,
            commands::delete_queue,
            commands::start_queue,
            commands::stop_queue,
            commands::next_schedule_runs,
            commands::cancel_post_action,
            commands::upsert_category,
            commands::delete_category,
            commands::grabber_projects,
            commands::start_grabber,
            commands::stop_grabber,
            commands::delete_grabber_project,
            commands::download_grabbed,
            commands::export_list,
            commands::import_list,
            commands::export_settings,
            commands::import_settings,
            commands::export_diagnostics,
            commands::tool_status,
            commands::ensure_tools,
            commands::update_ytdlp,
            commands::integration_status,
            commands::repair_integration,
            commands::extension_dir,
            commands::extension_folder,
            commands::open_browser,
            commands::open_extension_store,
            commands::play_sound,
            commands::open_details,
            commands::open_window,
            commands::toggle_mini,
            commands::toggle_dropzone,
            commands::show_main,
            commands::main_window_starts_visible,
            commands::native_material,
            commands::app_run_id,
            commands::set_ui_language,
            commands::remove_deleted_files,
            commands::set_autostart,
            commands::quit_app,
            commands::free_space,
            commands::data_dir,
            commands::clipboard_read,
            commands::clipboard_write,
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

/// Core events go to the UI as the `core` event, as on desktop; the ones that open a window
/// on desktop open its screen here, and finished/failed downloads show a notification.
fn spawn_event_forwarder(app: AppHandle, core: Core) {
    let mut rx = core.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            let event = match rx.recv().await {
                Ok(e) => e,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!("the UI missed {n} events; sending it the list again");
                    let items = core.bootstrap().items;
                    let _ = app.emit("core", &CoreEvent::ItemsAdded(items));
                    continue;
                }
                Err(_) => break,
            };
            side_effects(&app, &core, &event);
            let _ = app.emit("core", &event);
        }
    });
}

fn side_effects(app: &AppHandle, core: &Core, event: &CoreEvent) {
    let settings = core.settings();
    let notify = |title: &str, body: &str| {
        if settings.general.notifications {
            let title = crate::i18n::tr(title, &[]);
            let _ = app.notification().builder().title(title).body(body).show();
        }
    };
    match event {
        CoreEvent::CaptureRequested(info) => {
            let _ = windows::open(app, "capture", Some(&info.id));
        }
        CoreEvent::BatchRequested(info) => {
            let _ = windows::open(app, "batch", Some(&info.id));
        }
        CoreEvent::VideoRequested(info) => {
            let _ = windows::open(app, "video", Some(&info.id));
        }
        CoreEvent::Completed(item) => notify("Download complete", &item.file_name),
        CoreEvent::Failed(item) => notify(
            "Download failed",
            &format!(
                "{}\n{}",
                item.file_name,
                item.error.clone().unwrap_or_default()
            ),
        ),
        CoreEvent::QueueFinished { name, .. } => notify(
            "Queue finished",
            &crate::i18n::tr("{name} has no more downloads.", &[("name", name)]),
        ),
        CoreEvent::Notify { title, body } => notify(title, body),
        CoreEvent::OpenTorrent { source } => {
            let _ = windows::open(app, "torrent", Some(&hex(source)));
        }
        CoreEvent::OpenModel { source } => {
            let id = (!source.is_empty()).then(|| hex(source));
            let _ = windows::open(app, "model", id.as_deref());
        }
        CoreEvent::ShowMain => windows::show_main(app),
        CoreEvent::ExitRequested => app.exit(0),
        _ => {}
    }
}

/// Hex-encode an argument so it can travel inside a route (as `encode_path` in main.rs).
fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

/// Stand-ins for the desktop `windows`, `tray` and `integration` modules used by
/// `commands.rs`.
pub(crate) mod shell {
    pub mod windows {
        use std::sync::atomic::AtomicBool;
        use tauri::{AppHandle, Emitter};

        /// There is one screen, and it is always "wanted".
        pub static MAIN_WANTED: AtomicBool = AtomicBool::new(true);

        /// Asks the UI to show `route` (`/capture/<id>`, `/addurl`, …); `""` is the main list.
        fn navigate(app: &AppHandle, route: String) -> tauri::Result<()> {
            app.emit("android-navigate", route)
        }

        pub fn open(app: &AppHandle, kind: &str, id: Option<&str>) -> tauri::Result<()> {
            let route = match id {
                Some(id) => format!("/{kind}/{id}"),
                None => format!("/{kind}"),
            };
            navigate(app, route)
        }

        pub fn open_details(app: &AppHandle, id: &str) -> tauri::Result<()> {
            open(app, "details", Some(id))
        }

        /// Same route as `open_tools` in windows.rs.
        pub fn open_tools(app: &AppHandle, request: &serde_json::Value) -> tauri::Result<()> {
            let tab = match request.get("tab").and_then(|t| t.as_str()) {
                Some("shrink") => "shrink",
                _ => "convert",
            };
            let has_files = request
                .get("paths")
                .and_then(|p| p.as_array())
                .is_some_and(|p| !p.is_empty());
            let route = if has_files {
                let hex: String = request
                    .to_string()
                    .bytes()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                format!("/tools/{tab}/{hex}")
            } else {
                format!("/tools/{tab}")
            };
            navigate(app, route)
        }

        pub fn toggle_mini(_app: &AppHandle) -> tauri::Result<bool> {
            Ok(false)
        }

        pub fn toggle_dropzone(_app: &AppHandle) -> tauri::Result<bool> {
            Ok(false)
        }

        pub fn show_main(app: &AppHandle) {
            let _ = navigate(app, String::new());
        }
    }

    pub mod tray {
        use tauri::AppHandle;

        pub fn refresh(_app: &AppHandle) {}

        pub fn relabel(_app: &AppHandle) {}
    }

    /// No browser extension on Android: native messaging doesn't exist there.
    pub mod integration {
        use std::path::PathBuf;
        use tauri::AppHandle;

        const UNSUPPORTED: &str = "The browser extension can’t connect to Prism on Android. Use Add URL, or share a link to Prism.";

        pub fn status() -> serde_json::Value {
            serde_json::json!({
                "hostPath": null,
                "hostExists": false,
                "browsers": [],
                "extensionId": "",
                "firefoxExtensionId": "",
                "android": true,
            })
        }

        pub fn register() -> Result<serde_json::Value, String> {
            Err(UNSUPPORTED.into())
        }

        pub fn extension_dir(_app: &AppHandle) -> Option<PathBuf> {
            None
        }

        pub fn extension_folder(_app: &AppHandle, _firefox: bool) -> Option<PathBuf> {
            None
        }

        pub fn open_browser(_browser: &str) -> Result<(), String> {
            Err(UNSUPPORTED.into())
        }

        pub fn store_url(browser: &str) -> &'static str {
            if browser == "firefox" {
                "https://addons.mozilla.org/firefox/addon/prism-download-manager/"
            } else {
                "https://chromewebstore.google.com/detail/prism-download-manager/mmcdeiglkbfbicdjboocmhehodogilfl"
            }
        }

        /// Lets `open_extension_store` fall back to opening the store page as a link.
        pub fn open_extension_store(_browser: &str) -> Result<(), String> {
            Err(UNSUPPORTED.into())
        }
    }
}

use shell::windows;
