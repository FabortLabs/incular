#[cfg(target_os = "linux")]
#[path = "appimage.rs"]
mod appimage;
#[path = "updates.rs"]
mod updates;
