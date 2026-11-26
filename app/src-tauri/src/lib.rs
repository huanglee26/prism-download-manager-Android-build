//! Prism as a library: only Android uses it, where Tauri loads the app as a shared library.
//! The desktop app is the `prism` binary (`main.rs`) and doesn't use this crate.

#[cfg(target_os = "android")]
#[path = "commands.rs"]
mod commands;
#[cfg(target_os = "android")]
#[path = "i18n.rs"]
mod i18n;
#[cfg(target_os = "android")]
mod mobile;

// What commands.rs reaches through `crate::` on desktop (main.rs and its modules).
#[cfg(target_os = "android")]
use mobile::shell::{integration, tray, windows};
#[cfg(target_os = "android")]
pub(crate) use mobile::{
    ANDROID_FILES_HINT, STARTED_IN_BACKGROUND, apply_shell_settings, native_material_supported,
    quit,
};
