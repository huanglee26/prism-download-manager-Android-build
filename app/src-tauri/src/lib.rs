//! Prism as a library: only Android uses it, where Tauri loads the app as a shared library.
//! The desktop app is the `prism` binary (`main.rs`) and doesn't use this crate.

#[cfg(target_os = "android")]
mod mobile;
