//! WGPU driver selection, independent of widget state and presentation.
//!
//! Android has to open one backend at a time: Vulkan can claim the window.
//! Linux does the same when the GLES fallback is compiled. Other targets keep
//! their existing selection paths. The platform facts are inputs to a pure
//! policy, not evidence that an individual driver actually succeeded.
use std::sync::{Mutex, OnceLock, PoisonError};
use wgpu::Backends;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum System {
    Android,
    Linux,
}

const fn native_system() -> System {
    if cfg!(target_os = "android") {
        System::Android
    } else {
        System::Linux
    }
}

#[derive(Default)]
struct AndroidFacts<'a> {
    api: Option<u32>,
    vendor_api: Option<u32>,
    hardware: &'a str,
    model: &'a str,
    client_id: &'a str,
    board: &'a str,
    mediatek: bool,
    qemu_pipe: bool,
}

// Flutter 3.50.0, commit ab2912035e160d9cad6306df307576da6128ebdb,
// shell/platform/android/android_context_dynamic_impeller.cc. These known
// AHB import/driver problems also matter to WGPU's external-texture paths.
// This is a driver policy only; the renderer remains WGPU.
const BAD_BOARDS: &[&str] = &[
    "exynos7870",
    "exynos7880",
    "exynos7872",
    "exynos7884",
    "exynos7885",
    "exynos7904",
    "exynos8890",
    "exynos8895",
    "exynos9609",
    "exynos9610",
    "exynos9611",
    "exynos9810",
    "exynos9820",
    "exynos9825",
    "rk30sdk",
];

fn avoid_android_vulkan(facts: &AndroidFacts<'_>) -> bool {
    matches!(facts.hardware, "goldfish" | "ranchu" | "qemu")
        || facts.model.contains("gphone")
        || facts.qemu_pipe
        || facts.client_id == "android-huawei"
        || (facts.mediatek && facts.vendor_api.or(facts.api).is_some_and(|api| api < 32))
        || BAD_BOARDS.contains(&facts.board)
}

/// A known crash-prone device or an interrupted Vulkan startup uses GLES
/// only when compiled. A Vulkan-only build still retains its selected backend;
/// an explicitly requested backend is never passed through this policy.
fn backend_order(
    system: System,
    facts: &AndroidFacts<'_>,
    enabled: Backends,
    interrupted: bool,
) -> [Option<Backends>; 2] {
    let vk = enabled
        .contains(Backends::VULKAN)
        .then_some(Backends::VULKAN);
    let gl = enabled.contains(Backends::GL).then_some(Backends::GL);
    if gl.is_some() && (interrupted || (system == System::Android && avoid_android_vulkan(facts))) {
        return [gl, None];
    }
    if vk.is_some() { [vk, gl] } else { [gl, None] }
}

#[derive(Debug)]
struct BackendTurns {
    order: [Option<Backends>; 2],
    index: usize,
}

impl BackendTurns {
    fn current(&self) -> Option<Backends> {
        self.order[self.index]
    }

    /// Advance only when the named backend is still current. Concurrent
    /// errors from the previous context cannot give the next backend up.
    /// Exhaustion resets the round for a later, paced device-recovery attempt.
    fn give_up(&mut self, failed: Backends) -> bool {
        if self.current() != Some(failed) {
            return self.current().is_some();
        }
        if self.index == 0 && self.order[1].is_some() {
            self.index = 1;
            true
        } else {
            self.index = 0;
            false
        }
    }
}

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use std::ffi::{CStr, CString, c_char, c_int, c_void};

    unsafe extern "C" {
        fn __system_property_get(name: *const c_char, value: *mut c_char) -> c_int;
        fn __system_property_find(name: *const c_char) -> *const c_void;
    }

    fn has_property(name: &str) -> bool {
        let Ok(name) = CString::new(name) else {
            return false;
        };
        // SAFETY: the name is NUL terminated; only presence is queried.
        !unsafe { __system_property_find(name.as_ptr()) }.is_null()
    }

    pub(crate) fn property(name: &str) -> String {
        let Ok(name) = CString::new(name) else {
            return String::new();
        };
        // Bionic PROP_VALUE_MAX is 92, including NUL. The public property
        // getter truncates the old fixed-buffer form to this size.
        let mut value = [0 as c_char; 92];
        // SAFETY: NUL-terminated input and a PROP_VALUE_MAX writable buffer.
        let length = unsafe { __system_property_get(name.as_ptr(), value.as_mut_ptr()) };
        if length <= 0 || length as usize >= value.len() {
            return String::new();
        }
        // SAFETY: successful property_get writes the terminator in the buffer.
        unsafe { CStr::from_ptr(value.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    }

    pub(super) fn order(enabled: Backends, interrupted: bool) -> [Option<Backends>; 2] {
        let vendor_sdk = property("ro.vendor.build.version.sdk");
        backend_order(
            native_system(),
            &AndroidFacts {
                api: property("ro.build.version.sdk").parse().ok(),
                vendor_api: (!vendor_sdk.is_empty()).then(|| vendor_sdk.parse().unwrap_or(0)),
                hardware: &property("ro.hardware"),
                model: &property("ro.product.model"),
                client_id: &property("ro.com.google.clientidbase"),
                board: &property("ro.product.board"),
                mediatek: has_property("ro.vendor.mediatek.platform"),
                qemu_pipe: std::path::Path::new("/dev/qemu_pipe").exists(),
            },
            enabled,
            interrupted,
        )
    }
}

#[cfg(target_os = "android")]
pub(crate) use android::property as android_property;

/// Explicit choices belong to the caller, including an explicit list or
/// named adapter. Nothing in the automatic policy overrides them.
pub(crate) fn automatic() -> bool {
    std::env::var_os("WGPU_BACKEND").is_none() && std::env::var_os("WGPU_ADAPTER_NAME").is_none()
}

fn turns() -> &'static Mutex<BackendTurns> {
    static TURNS: OnceLock<Mutex<BackendTurns>> = OnceLock::new();
    TURNS.get_or_init(|| {
        let enabled = wgpu::Instance::enabled_backend_features();
        let interrupted = enabled.contains(Backends::GL) && crate::gpu_startup::interrupted();
        #[cfg(target_os = "android")]
        let order = android::order(enabled, interrupted);
        #[cfg(target_os = "linux")]
        let order = backend_order(
            native_system(),
            &AndroidFacts::default(),
            enabled,
            interrupted,
        );
        Mutex::new(BackendTurns { order, index: 0 })
    })
}

pub(crate) fn current() -> Option<Backends> {
    automatic()
        .then(|| {
            turns()
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .current()
        })
        .flatten()
}

pub(crate) fn give_up(failed: Backends) -> bool {
    automatic()
        && turns()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .give_up(failed)
}

pub(crate) fn give_up_current() -> bool {
    current().is_some_and(give_up)
}

#[cfg(test)]
#[path = "../tests/unit/backend_policy.rs"]
mod tests;

/// Opens each eligible backend at most once in this round, with its own
/// instance/surface. The injected open/next operations also let tests exercise
/// the exact failure sequence without requiring a broken physical GPU.
pub(crate) async fn try_backends<T, E>(
    mut backend: Backends,
    mut open: impl AsyncFnMut(Backends) -> Result<T, E>,
    mut next: impl FnMut(Backends) -> Option<Backends>,
) -> Result<T, E> {
    let mut tried = Backends::empty();
    loop {
        tried |= backend;
        match open(backend).await {
            Ok(value) => return Ok(value),
            Err(error) => {
                let Some(alternate) = next(backend).filter(|value| !tried.contains(*value)) else {
                    return Err(error);
                };
                backend = alternate;
            }
        }
    }
}

/// Only the first successful presentation settles startup. A later device
/// loss remains the host's usual recovery, not a startup policy decision.
pub(crate) struct StartupState {
    backend: Backends,
    settled: std::sync::atomic::AtomicBool,
    switched: std::sync::atomic::AtomicBool,
    decision: Mutex<()>,
}

impl StartupState {
    pub(crate) fn new(backend: Backends) -> Self {
        Self {
            backend,
            settled: false.into(),
            switched: false.into(),
            decision: Mutex::new(()),
        }
    }

    pub(crate) fn guard(&self) -> Option<crate::gpu_startup::Guard> {
        (self.backend == Backends::VULKAN
            && !self.settled.load(std::sync::atomic::Ordering::Acquire)
            && wgpu::Instance::enabled_backend_features().contains(Backends::GL))
        .then(crate::gpu_startup::arm)
        .flatten()
    }

    pub(crate) fn presented(&self) {
        use std::sync::atomic::Ordering;
        if !self.settled.load(Ordering::Acquire) {
            let _decision = self.decision.lock().unwrap_or_else(PoisonError::into_inner);
            self.settled.store(true, Ordering::Release);
        }
    }

    pub(crate) fn switched(&self) -> bool {
        self.switched.load(std::sync::atomic::Ordering::Acquire)
    }

    pub(crate) fn advance_after(&self, error: &crate::RendererError, creating: bool) -> bool {
        self.advance_after_with(error, creating, give_up)
    }

    fn advance_after_with(
        &self,
        error: &crate::RendererError,
        creating: bool,
        advance: impl FnOnce(Backends) -> bool,
    ) -> bool {
        // A malformed display list, invalid clip, oversized user image or
        // shader request is not a reason to abandon the graphics driver.
        if !retryable_startup_error(error, creating) {
            return false;
        }
        use std::sync::atomic::Ordering;
        // Only the first presentation or driver failure makes this decision.
        // A device-loss callback and compositor failure can arrive together;
        // hold the decision lock until the next backend has been published.
        let _decision = self.decision.lock().unwrap_or_else(PoisonError::into_inner);
        if self.settled.load(Ordering::Acquire) {
            return false;
        }
        let switched = advance(self.backend);
        self.switched.store(switched, Ordering::Release);
        self.settled.store(true, Ordering::Release);
        switched
    }
}

fn retryable_startup_error(error: &crate::RendererError, creating: bool) -> bool {
    use crate::RendererError::*;
    matches!(
        error,
        DeviceLost | SurfaceValidation | DriverInitialization(_) | OutOfMemory
    ) || (creating
        && matches!(
            error,
            Surface(_)
                | SurfaceAlpha(_)
                | SurfaceConfigurationUnsupported
                | PipelineCreation { .. }
                | GpuProfiler(_)
                | GlyphAtlasPageTooLarge { .. }
        ))
}
