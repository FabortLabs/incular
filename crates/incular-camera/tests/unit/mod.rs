//! Private parts that a test camera does not reach.

#[cfg(target_os = "linux")]
mod mjpeg;
#[cfg(any(target_os = "linux", target_os = "windows"))]
mod mode;
#[cfg(target_os = "windows")]
mod windows;
