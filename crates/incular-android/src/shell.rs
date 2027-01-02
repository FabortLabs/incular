//! JNI entry points called by `dev.incular.IncularNative`, all on the main
//! thread.
//!
//! The engine lives in a main-thread `thread_local`: every JNI callback, the
//! Choreographer callback and the looper wake callback run on that thread,
//! and none of them re-enters another while it holds the engine.

use incular_core::{
    NormalizedPressure, PointerDeviceKind, PointerPhase, SECONDARY_POINTER_BUTTON, StylusMetadata,
    StylusOrientation, TERTIARY_POINTER_BUTTON,
    time::{Duration, Instant},
};
use incular_mobile::{
    MobileEngine, MobileEnvironment, MobileFeedback, MouseCursor, ScrollSample,
    SystemChromeCommand, TouchSample, sample_time,
};
use incular_platform::{
    PhysicalSize, PlatformEvent, ProcessTextRequest, SystemUiOverlayStyle, TextInputCommand,
    TextSelectionActionRequest, canonicalize_system_locales,
};
use incular_runtime::RuntimeWake;
use jni_sys::{
    JNI_ERR, JNI_OK, JNI_VERSION_1_6, JNIEnv, JavaVM, jboolean, jclass, jfloat, jint, jintArray,
    jlong, jobject, jstring,
};
use ndk::native_window::NativeWindow;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use std::{
    cell::{Cell, RefCell},
    f32::consts::{FRAC_PI_2, TAU},
    ffi::{CString, c_char, c_int, c_long, c_void},
    io::{Read, Write},
    os::{fd::AsRawFd, unix::net::UnixStream},
    sync::Arc,
};

use crate::{
    accessibility::{AccessibilityBridge, VirtualEvent},
    activity_reports::{SettingsReport, ViewportReport},
    back_bridge::{self, ActivityLifecycle, BackOwnership},
};

mod accessibility;
pub(crate) mod activities;
mod background;
mod clipboard;
mod feedback;
mod files;
mod icon;
mod java;
mod links;
#[cfg(feature = "media")]
mod media;
mod network;
mod notifications;
mod package_files;
mod permissions;
mod platform_views;
mod screen;
mod share;
#[cfg(feature = "store-review")]
mod store_review;
mod system_chrome;
mod text_input;
mod text_services;
mod ui_work;
mod web_auth;

use java::method;

unsafe extern "C" {
    /// The C entry point rustc generates for the app's binary. The app is
    /// linked as a shared object (`-shared`), so its ordinary `main` runs
    /// here, inside the activity, and installs the application.
    fn main(argc: c_int, argv: *const *const c_char) -> c_int;
}

struct AndroidShell {
    engine: MobileEngine,
    applied_frame_rate: u16,
    /// Read end of the wake socket, polled by the main looper.
    wake_reader: UnixStream,
    density: f32,
    /// Kept as reported: the activity sends both before the surface tells the
    /// density they are scaled by.
    viewport: ViewportReport,
    settings: Option<SettingsReport>,
    environment: MobileEnvironment,
    back_ownership: BackOwnership,
    lifecycle: ActivityLifecycle,
    accessibility: AccessibilityBridge,
    /// Android started the app for a background task, and no activity has
    /// shown it yet.
    awaits_activity: bool,
    /// What the last calls gave the screen reader to report.
    accessibility_events: Vec<VirtualEvent>,
}

impl AndroidShell {
    /// Scales what the activity reported and republishes the environment.
    fn publish_environment(&mut self) {
        self.viewport.apply(self.density, &mut self.environment);
        if let Some(settings) = self.settings {
            settings.apply(self.density, &mut self.environment);
        }
        self.environment.accessible_navigation = self.accessibility.is_in_use();
        self.engine.set_environment(self.environment.clone());
    }
}

thread_local! {
    static SHELL: RefCell<Option<AndroidShell>> = const { RefCell::new(None) };
    static FRAME_POSTED: Cell<bool> = const { Cell::new(false) };
    static FRAME_WAKE: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Forwards Android 14+ predictive Back stages on the main thread.
extern "system" fn native_back_gesture(
    _env: *mut JNIEnv,
    _class: jclass,
    phase: jint,
    x: jfloat,
    y: jfloat,
    progress: jfloat,
    edge: jint,
) -> jboolean {
    let mut handled = false;
    with_shell(|shell| {
        let Some(event) = back_bridge::gesture(phase, x, y, progress, edge, shell.density) else {
            return;
        };
        handled = shell.engine.back_gesture(event);
    });
    jboolean::from(handled)
}

/// The platform requests a shell drains after running the engine.
#[derive(Default)]
struct PlatformRequests {
    text_input: Vec<TextInputCommand>,
    feedback: Vec<MobileFeedback>,
    start_stylus_handwriting: bool,
    system_ui_overlay_style: Option<SystemUiOverlayStyle>,
    system_chrome: Vec<SystemChromeCommand>,
    selection_actions: Vec<TextSelectionActionRequest>,
    process_text: Vec<ProcessTextRequest>,
    cursor: Option<MouseCursor>,
    back_ownership: Option<bool>,
    deferred_host_back: bool,
    first_frame: bool,
    platform_views: platform_views::Commands,
    accessibility: Vec<VirtualEvent>,
}

impl PlatformRequests {
    fn take(shell: &mut AndroidShell) -> Self {
        Self {
            text_input: shell.engine.take_text_input_commands(),
            feedback: shell.engine.take_feedback(),
            start_stylus_handwriting: shell.engine.take_android_stylus_handwriting_start(),
            system_ui_overlay_style: shell.engine.take_system_ui_overlay_style(),
            system_chrome: shell.engine.take_system_chrome_commands(),
            selection_actions: shell.engine.take_text_selection_actions(),
            process_text: shell.engine.take_process_text_requests(),
            cursor: shell.engine.take_mouse_cursor(),
            back_ownership: None,
            deferred_host_back: shell.engine.take_deferred_host_back(),
            first_frame: shell.engine.take_first_frame(),
            accessibility: accessibility::take_events(shell),
            // The events name the views a reader has to leave.
            platform_views: platform_views::Commands::take(shell),
        }
    }

    /// Applies them outside the engine borrow: Kotlin may call back in.
    fn apply(self) {
        text_input::apply(self.text_input);
        if self.start_stylus_handwriting {
            java::call_void(c"startScribe", c"()V", &[]);
        }
        feedback::apply(self.feedback);
        if let Some(style) = self.system_ui_overlay_style {
            system_chrome::apply_style(style);
        }
        for command in self.system_chrome {
            system_chrome::apply(command);
        }
        for action in &self.selection_actions {
            text_services::perform(action);
        }
        for request in self.process_text {
            text_services::process(&request);
        }
        if let Some(cursor) = self.cursor {
            system_chrome::show_cursor(cursor);
        }
        if let Some(handles) = self.back_ownership {
            java::call_void(
                c"setFrameworkHandlesBack",
                c"(Z)V",
                &[java::Arg::Bool(handles)],
            );
        }
        if self.deferred_host_back {
            java::call_void(c"finishAfterDeferredBack", c"()V", &[]);
        }
        if self.first_frame {
            java::call_void(c"firstFrameShown", c"()V", &[]);
        }
        // Before the events: a reader may look at the views at once.
        self.platform_views.apply();
        accessibility::send(&self.accessibility);
    }
}

/// Runs `f` on the engine, then applies the text input commands it queued
/// (outside the borrow: Kotlin may call back in) and schedules a frame.
fn with_shell(f: impl FnOnce(&mut AndroidShell)) {
    let requests = SHELL.with(|shell| {
        shell
            .borrow_mut()
            .as_mut()
            .map_or_else(PlatformRequests::default, |shell| {
                f(shell);
                PlatformRequests::take(shell)
            })
    });
    requests.apply();
    schedule_frame_if_needed();
}

/// Wakes the main looper from Tokio worker threads.
struct LooperWake(UnixStream);

impl RuntimeWake for LooperWake {
    fn wake(&self) {
        // A full socket buffer already guarantees a pending wake.
        let _ = (&self.0).write(&[1]);
    }
}

/// An `ANativeWindow` as a WGPU surface target.
struct AndroidSurface(NativeWindow);

impl HasWindowHandle for AndroidSurface {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.0.window_handle()
    }
}

impl HasDisplayHandle for AndroidSurface {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::android())
    }
}

fn schedule_frame_if_needed() {
    schedule_frame(false);
}

fn schedule_frame(again: bool) {
    let (wanted, wake, rate) = SHELL.with(|shell| {
        shell
            .borrow_mut()
            .as_mut()
            .map_or((false, None, None), |shell| {
                let wanted = again || shell.engine.wants_frame();
                let rate = match shell.engine.native_frame_rate() {
                    incular_platform::FrameRatePreference::Automatic => 0,
                    incular_platform::FrameRatePreference::AtMost(rate)
                    | incular_platform::FrameRatePreference::Exactly(rate) => rate.hz(),
                };
                let change = (shell.applied_frame_rate != rate).then_some(rate);
                shell.applied_frame_rate = rate;
                (
                    wanted,
                    (!wanted).then(|| shell.engine.frame_deadline()).flatten(),
                    change,
                )
            })
    });
    if let Some(rate) = rate {
        java::call_void(
            c"setFrameRateHint",
            c"(I)V",
            &[java::Arg::Int(i32::from(rate))],
        );
    }
    if FRAME_WAKE.replace(wake) != wake {
        // A Handler can cancel the previous deadline when a preference,
        // focus, or frame changes. Round up so a sub-ms remainder cannot
        // reschedule itself repeatedly before the deadline.
        let millis = wake.map_or(-1, |at| {
            (at.saturating_duration_since(Instant::now()).as_millis() + 1).min(i32::MAX as u128)
                as i32
        });
        java::call_void(c"setFrameWakeDelay", c"(I)V", &[java::Arg::Int(millis)]);
    }
    if wanted {
        post_frame();
    }
}

extern "system" fn native_wake_frame(_env: *mut JNIEnv, _class: jclass) {
    FRAME_WAKE.set(None);
    schedule_frame_if_needed();
}

fn post_frame() {
    if FRAME_POSTED.replace(true) {
        return;
    }
    // SAFETY: called on the main thread, which has a Looper and therefore a
    // Choreographer; the callback takes no data pointer.
    unsafe {
        let choreographer = ndk_sys::AChoreographer_getInstance();
        if choreographer.is_null() {
            FRAME_POSTED.set(false);
            return;
        }
        #[allow(deprecated)]
        ndk_sys::AChoreographer_postFrameCallback(
            choreographer,
            Some(on_frame),
            std::ptr::null_mut(),
        );
    }
}

unsafe extern "C" fn on_frame(_frame_time_nanos: c_long, _data: *mut c_void) {
    FRAME_POSTED.set(false);
    let (again, requests) = SHELL.with(|shell| {
        shell.borrow_mut().as_mut().map_or_else(
            || (false, PlatformRequests::default()),
            |shell| {
                let again = shell.engine.frame(Instant::now());
                let mut requests = PlatformRequests::take(shell);
                // Back availability reads the committed retained tree.
                // Only sample after frame work, not on every pointer or JNI call.
                requests.back_ownership = shell
                    .back_ownership
                    .update(shell.engine.framework_handles_back());
                (again, requests)
            },
        )
    });
    requests.apply();
    schedule_frame(again);
}

unsafe extern "C" fn on_wake(_fd: c_int, _events: c_int, _data: *mut c_void) -> c_int {
    with_shell(|shell| {
        let mut buffer = [0_u8; 64];
        while matches!((&shell.wake_reader).read(&mut buffer), Ok(n) if n > 0) {}
        shell.engine.process_runtime_work();
    });
    ui_work::run();
    1
}

/// Logs `tracing` events to logcat unless the app's `main` installed its own
/// subscriber, as on iOS and desktop where the app owns logging.
fn install_fallback_subscriber() {
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .without_time()
        .try_init();
}

/// Android discards stdout and stderr. Pipe both into logcat so `println!`,
/// panics and `tracing` output are visible with `adb logcat -s Incular`.
fn redirect_stdio_to_logcat() {
    let mut fds = [0 as c_int; 2];
    // SAFETY: `fds` has room for the two descriptors `pipe` writes.
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        return;
    }
    let [read, write] = fds;
    // SAFETY: duplicating a valid pipe descriptor onto the standard streams.
    unsafe {
        libc::dup2(write, libc::STDOUT_FILENO);
        libc::dup2(write, libc::STDERR_FILENO);
        libc::close(write);
    }
    let _ = std::thread::Builder::new()
        .name("incular-logcat".into())
        .spawn(move || {
            use std::{io::BufRead, os::fd::FromRawFd};
            // SAFETY: this thread takes sole ownership of the read end.
            let reader = std::io::BufReader::new(unsafe { std::fs::File::from_raw_fd(read) });
            let tag = c"Incular";
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(text) = CString::new(line) {
                    // SAFETY: both strings are NUL-terminated and outlive the call.
                    unsafe {
                        ndk_sys::__android_log_write(
                            ndk_sys::android_LogPriority::ANDROID_LOG_INFO.0 as c_int,
                            tag.as_ptr(),
                            text.as_ptr(),
                        );
                    }
                }
            }
        });
}

fn device_kind(tool_type: jint) -> PointerDeviceKind {
    // MotionEvent.TOOL_TYPE_* values.
    match tool_type {
        1 => PointerDeviceKind::Touch,
        2 => PointerDeviceKind::Stylus,
        3 => PointerDeviceKind::Mouse,
        4 => PointerDeviceKind::InvertedStylus,
        _ => PointerDeviceKind::Unknown,
    }
}

/// Publishes the JVM and the application context through `ndk-context`, where
/// Rust crates that call into Android (opening URLs, audio, certificate
/// verification) look for them, and initializes rustls-platform-verifier when
/// the `platform-verifier` feature is on.
///
/// # Safety
///
/// `env` is the calling thread's valid JNI env and `context` a live local
/// reference to an `android.content.Context`.
unsafe fn publish_android_context(env: *mut JNIEnv, context: jobject) {
    // SAFETY: the caller's `env` is valid; both functions come from its table.
    let (vm, global) = unsafe {
        let mut vm: *mut JavaVM = std::ptr::null_mut();
        let (Some(get_java_vm), Some(new_global_ref)) = ((**env).GetJavaVM, (**env).NewGlobalRef)
        else {
            return;
        };
        if get_java_vm(env, &raw mut vm) != JNI_OK || context.is_null() {
            eprintln!("Incular: cannot reach the JavaVM or the application context");
            return;
        }
        // A process-lifetime global reference: the application context
        // outlives every activity, and ndk-context hands it out forever.
        (vm, new_global_ref(env, context))
    };
    // SAFETY: `vm` and `global` are valid for the life of the process, and
    // this runs once (see `native_create`).
    unsafe { ndk_context::initialize_android_context(vm.cast(), global.cast()) };
    #[cfg(feature = "platform-verifier")]
    {
        use jni::errors::LogErrorAndDefault;
        use jni::objects::JObject;
        // SAFETY: as above; the env belongs to this thread for the call.
        let mut unowned = unsafe { jni::EnvUnowned::from_raw(env.cast()) };
        unowned
            .with_env(|env| {
                // SAFETY: `global` is a live global reference to a Context.
                let context = unsafe { JObject::from_raw(env, global.cast()) };
                rustls_platform_verifier::android::init_with_env(env, context)
            })
            .resolve::<LogErrorAndDefault>();
    }
}

/// Starts the app, for a background task if there is no activity, or hands it to
/// a new activity. Returns false when the library exported no application.
extern "system" fn native_create(
    env: *mut JNIEnv,
    _class: jclass,
    context: jobject,
    files_dir: jstring,
    has_activity: jboolean,
    ended_by_system: jboolean,
) -> jboolean {
    static STDIO: std::sync::Once = std::sync::Once::new();
    STDIO.call_once(|| {
        redirect_stdio_to_logcat();
        // SAFETY: JNI passes a valid env and a local `Context` reference;
        // `Once` keeps the process-wide registration to one call.
        unsafe { publish_android_context(env, context) };
        // SAFETY: as above.
        unsafe { package_files::install(env, context) };
    });
    let reattached = SHELL.with(|shell| {
        let mut shell = shell.borrow_mut();
        if let Some(shell) = shell.as_mut() {
            // Keep the running engine, but replay ownership to the new
            // Activity: the old instance unregistered its callback.
            shell.back_ownership.await_activity_lifecycle();
            // The new view turns its own accessibility on.
            shell.accessibility.set_enabled(false);
            true
        } else {
            false
        }
    });
    if reattached {
        begin_launch(ended_by_system != 0);
        // The new view has no input connection for the field with the focus.
        with_shell(|shell| {
            shell
                .engine
                .platform_event(PlatformEvent::RequestExistingTextInputState);
        });
        return 1;
    }
    #[cfg(feature = "devtools")]
    let mut devtools_root = None;
    // SAFETY: JNI passes a valid env and a local `String` reference.
    match unsafe { java::string_from_java(env, files_dir) } {
        // Android has no `$HOME` project directories; restoration and other
        // application data live under the app's private files directory.
        Some(files_dir) => {
            #[cfg(feature = "devtools")]
            {
                devtools_root = Some(std::path::PathBuf::from(&files_dir));
            }
            _ = incular_platform::set_application_data_root(files_dir.into());
        }
        None => eprintln!("Incular: cannot read the app's files directory"),
    }
    files::set_cache_root();
    #[cfg(feature = "media")]
    media::install();
    // SAFETY: the app binary's C `main` runs its Rust `main` on this (main)
    // thread; std accepts an empty argument vector.
    unsafe { main(0, std::ptr::null()) };
    install_fallback_subscriber();
    let Some(mut application) = incular_mobile::take_application() else {
        eprintln!("Incular: the app's main returned without calling incular::run");
        return 0;
    };
    let Ok((wake_reader, wake_writer)) = UnixStream::pair() else {
        incular_core::FlutterError::report_unhandled(
            "Android host",
            "cannot create the main-looper wake socket",
        );
        return 0;
    };
    let _ = wake_reader.set_nonblocking(true);
    let _ = wake_writer.set_nonblocking(true);
    // SAFETY: called on the main thread, whose looper outlives the process
    // lifetime of this descriptor; the callback takes no data pointer.
    unsafe {
        let looper = ndk_sys::ALooper_forThread();
        ndk_sys::ALooper_addFd(
            looper,
            wake_reader.as_raw_fd(),
            ndk_sys::ALOOPER_POLL_CALLBACK,
            ndk_sys::ALOOPER_EVENT_INPUT as c_int,
            Some(on_wake),
            std::ptr::null_mut(),
        );
    }
    let wake = Arc::new(LooperWake(wake_writer));
    ui_work::install(wake.clone());
    // The tasks that wait start background work at once, which has to wake the
    // looper: without an activity, nothing else does.
    application.set_wake_handler(wake.clone());
    application.install_background_work();
    permissions::install();
    clipboard::install();
    files::install();
    links::install();
    screen::install();
    feedback::install_haptics();
    share::install();
    network::install();
    icon::install();
    incular_platform::badge::install_unsupported();
    #[cfg(feature = "store-review")]
    store_review::install();
    #[cfg(not(feature = "store-review"))]
    incular_platform::store_review::install_unsupported();
    web_auth::install();
    notifications::install();
    background::install();
    let native_rate_supported = java::call_bool(c"supportsFrameRateHint", c"()Z", &[]);
    #[cfg(feature = "devtools")]
    let debug_wake = wake.clone();
    let mut engine =
        MobileEngine::new_with_frame_rate_support(application, wake, native_rate_supported);
    #[cfg(feature = "devtools")]
    if let Some(root) = devtools_root.as_deref()
        && engine.enable_devtools(root, debug_wake).is_err()
    {
        // No token/path contents are written to logcat.
        eprintln!("Incular DevTools: private launch rendezvous failed");
    }
    engine.begin_launch(ended_by_system != 0);
    engine.set_clipboard(Box::new(clipboard::AndroidClipboard));
    engine.set_android_stylus_handwriting_query(|| {
        java::call_bool(c"isScribeAvailable", c"()Z", &[])
    });
    SHELL.with(|shell| {
        *shell.borrow_mut() = Some(AndroidShell {
            engine,
            applied_frame_rate: 0,
            wake_reader,
            density: 1.0,
            viewport: ViewportReport::default(),
            settings: None,
            environment: MobileEnvironment::default(),
            back_ownership: BackOwnership::default(),
            lifecycle: ActivityLifecycle::default(),
            accessibility: AccessibilityBridge::new(),
            awaits_activity: true,
            accessibility_events: Vec::new(),
        });
    });
    if has_activity != 0 {
        begin_launch(ended_by_system != 0);
    }
    1
}

/// Does what waits for the first activity.
fn begin_launch(ended_by_system: bool) {
    let sensitivity = system_chrome::content_sensitivity();
    SHELL.with_borrow_mut(|shell| {
        if let Some(shell) = shell
            && std::mem::take(&mut shell.awaits_activity)
        {
            shell.engine.begin_launch(ended_by_system);
            if let Some(sensitivity) = sensitivity {
                shell.engine.set_content_sensitivity(sensitivity);
            }
        }
    });
}

extern "system" fn native_surface_created(
    env: *mut JNIEnv,
    _class: jclass,
    surface: jobject,
    width: jint,
    height: jint,
    density: jfloat,
) {
    // SAFETY: `env` and `surface` are the valid JNI arguments of this call.
    let Some(window) = (unsafe { NativeWindow::from_surface(env, surface) }) else {
        incular_core::FlutterError::report_unhandled(
            "Android host",
            "ANativeWindow_fromSurface failed",
        );
        return;
    };
    with_shell(|shell| {
        shell.density = density;
        shell.accessibility.set_metrics([width, height], density);
        let target = incular_wgpu::WindowSurfaceTarget::new(Arc::new(AndroidSurface(window)));
        shell.engine.surface_created(
            target,
            PhysicalSize::new(width.max(0) as u32, height.max(0) as u32),
            f64::from(density),
        );
        shell.publish_environment();
    });
}

extern "system" fn native_surface_changed(
    _env: *mut JNIEnv,
    _class: jclass,
    width: jint,
    height: jint,
    density: jfloat,
) {
    with_shell(|shell| {
        shell.density = density;
        shell.accessibility.set_metrics([width, height], density);
        shell.engine.surface_changed(
            PhysicalSize::new(width.max(0) as u32, height.max(0) as u32),
            f64::from(density),
        );
        shell.publish_environment();
    });
}

extern "system" fn native_surface_destroyed(_env: *mut JNIEnv, _class: jclass) {
    with_shell(|shell| shell.engine.surface_destroyed());
}

/// `action`: 0 down, 1 move, 2 up, 3 cancel, 4 hover enter, 5 hover exit.
/// Coordinates are physical pixels. `buttons` is the pressed-button mask and
/// `changed_button` the button that went down or up (0 when none).
/// `age_nanos` is how long ago the platform recorded the sample. `tilt` and
/// `orientation` are stylus axes in radians, NaN when the tool is not a stylus.
/// `event` is Kotlin's number for the event, for a native view that gets it.
#[allow(
    clippy::too_many_arguments,
    reason = "mirrors the JNI signature of IncularNative.nativeTouch"
)]
extern "system" fn native_touch(
    _env: *mut JNIEnv,
    _class: jclass,
    pointer: jint,
    device: jint,
    action: jint,
    x: jfloat,
    y: jfloat,
    pressure: jfloat,
    tool_type: jint,
    buttons: jint,
    changed_button: jint,
    age_nanos: jlong,
    tilt: jfloat,
    orientation: jfloat,
    event: jlong,
) {
    let phase = match action {
        0 => PointerPhase::Down,
        1 => PointerPhase::Move,
        2 => PointerPhase::Up,
        4 => PointerPhase::Enter,
        5 => PointerPhase::Exit,
        _ => PointerPhase::Cancel,
    };
    let buttons = u32::try_from(buttons).unwrap_or(0);
    let kind = device_kind(tool_type);
    let stylus = matches!(
        kind,
        PointerDeviceKind::Stylus | PointerDeviceKind::InvertedStylus
    )
    .then(|| stylus_metadata(tilt, orientation, buttons));
    let sample = TouchSample {
        pointer: u64::from(pointer.unsigned_abs()),
        device: u64::from(device as u32),
        phase,
        kind,
        x: f64::from(x),
        y: f64::from(y),
        pressure: NormalizedPressure::new(f64::from(pressure)),
        buttons,
        button: u32::try_from(changed_button)
            .ok()
            .filter(|button| *button != 0),
        stylus,
        time: time_from_age(age_nanos),
        embedder_id: event.cast_unsigned(),
    };
    with_shell(|shell| shell.engine.touch(sample));
}

/// `x`, `y` is the pointer position; `dx`, `dy` the scroll in physical pixels
/// (positive toward the bottom and right).
extern "system" fn native_scroll(
    _env: *mut JNIEnv,
    _class: jclass,
    x: jfloat,
    y: jfloat,
    dx: jfloat,
    dy: jfloat,
    age_nanos: jlong,
) {
    let time = time_from_age(age_nanos);
    with_shell(|shell| {
        shell.engine.scroll(ScrollSample {
            x: f64::from(x),
            y: f64::from(y),
            delta_x: f64::from(dx),
            delta_y: f64::from(dy),
            time,
        });
    });
}

fn time_from_age(nanos: jlong) -> Instant {
    let age = Duration::from_nanos(u64::try_from(nanos).unwrap_or(0));
    sample_time(Instant::now(), age)
}

/// Stylus tilt (zero perpendicular to the screen) and orientation (zero
/// pointing up the screen) as Incular's altitude and azimuth. The barrel
/// buttons arrive as the secondary and tertiary bits.
fn stylus_metadata(tilt: f32, orientation: f32, buttons: u32) -> StylusMetadata {
    StylusMetadata {
        orientation: (tilt.is_finite() && orientation.is_finite()).then(|| StylusOrientation {
            altitude: (FRAC_PI_2 - tilt).clamp(0.0, FRAC_PI_2),
            azimuth: (orientation - FRAC_PI_2).rem_euclid(TAU),
        }),
        barrel_button: buttons & (SECONDARY_POINTER_BUTTON | TERTIARY_POINTER_BUTTON) != 0,
    }
}

/// What covers or splits the view; see [`ViewportReport::from_values`].
extern "system" fn native_viewport(env: *mut JNIEnv, _class: jclass, values: jintArray) {
    // SAFETY: JNI passes this thread's environment and a valid array.
    let values = unsafe { java::ints_from_java(env, values) };
    let Some(viewport) = ViewportReport::from_values(&values) else {
        return;
    };
    with_shell(|shell| {
        shell.viewport = viewport;
        shell.publish_environment();
    });
}

/// The system settings `SystemSettings` reads: the flags of
/// [`SettingsReport`], the font scale, the touch slop in physical pixels, and
/// comma-separated BCP-47 locale tags in preference order. Tags that do not
/// parse are skipped; no usable tag keeps the default.
extern "system" fn native_settings(
    env: *mut JNIEnv,
    _class: jclass,
    flags: jint,
    text_scale: jfloat,
    touch_slop: jint,
    locales: jstring,
) {
    // SAFETY: JNI passes this thread's environment and a valid String reference.
    let tags = unsafe { java::string_from_java(env, locales) }.unwrap_or_default();
    let locales = canonicalize_system_locales(tags.split(','));
    with_shell(|shell| {
        shell.settings = Some(SettingsReport {
            flags,
            text_scale,
            touch_slop,
        });
        shell.environment.locales = (!locales.is_empty()).then_some(locales);
        shell.publish_environment();
    });
}

/// The user brought the system bars back, or they hid again.
extern "system" fn native_system_ui_changed(_env: *mut JNIEnv, _class: jclass, visible: jboolean) {
    with_shell(|shell| shell.engine.system_ui_changed(visible != 0));
}

extern "system" fn native_memory_warning(_env: *mut JNIEnv, _class: jclass) {
    with_shell(|shell| shell.engine.memory_warning());
}

/// `state`: 0 resumed, 1 paused, 2 stopped, 3 Activity detached. An
/// inactive Activity can still claim Back. Detachment resets only native
/// Back ownership so a retained engine can be attached to a new Activity.
extern "system" fn native_lifecycle(_env: *mut JNIEnv, _class: jclass, state: jint) {
    with_shell(|shell| {
        if let Some(state) = shell.back_ownership.on_activity_lifecycle(state) {
            let state = shell.lifecycle.on_activity(state);
            shell.engine.app_lifecycle(state);
        }
    });
}

extern "system" fn native_window_focus(_env: *mut JNIEnv, _class: jclass, focused: jboolean) {
    with_shell(|shell| {
        if let Some(state) = shell.lifecycle.on_window_focus(focused != 0) {
            shell.engine.app_lifecycle(state);
        }
    });
}

/// Registers the natives of `dev.incular.IncularNative` when the activity
/// loads the app library. Registration (instead of exported `Java_*`
/// symbols) keeps the functions alive in a binary linked as a shared object
/// and leaves Kotlin names free to change with one table.
///
/// # Safety
///
/// Called by the Android runtime with a valid `JavaVM`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn JNI_OnLoad(vm: *mut JavaVM, _reserved: *mut c_void) -> jint {
    let methods = [
        method(
            c"nativeCreate",
            c"(Landroid/content/Context;Ljava/lang/String;ZZ)Z",
            native_create as *mut c_void,
        ),
        method(
            c"nativeRunTask",
            c"(Ljava/lang/String;)V",
            background::native_run_task as *mut c_void,
        ),
        method(
            c"nativeStopTask",
            c"(Ljava/lang/String;)V",
            background::native_stop_task as *mut c_void,
        ),
        method(
            c"nativeStopWork",
            c"(J)V",
            background::native_stop_work as *mut c_void,
        ),
        method(
            c"nativeSurfaceCreated",
            c"(Landroid/view/Surface;IIF)V",
            native_surface_created as *mut c_void,
        ),
        method(
            c"nativeSurfaceChanged",
            c"(IIF)V",
            native_surface_changed as *mut c_void,
        ),
        method(
            c"nativeSurfaceDestroyed",
            c"()V",
            native_surface_destroyed as *mut c_void,
        ),
        method(
            c"nativeTouch",
            c"(IIIFFFIIIJFFJ)V",
            native_touch as *mut c_void,
        ),
        method(c"nativeScroll", c"(FFFFJ)V", native_scroll as *mut c_void),
        method(c"nativeViewport", c"([I)V", native_viewport as *mut c_void),
        method(
            c"nativeSettings",
            c"(IFILjava/lang/String;)V",
            native_settings as *mut c_void,
        ),
        method(
            c"nativeSystemUiChanged",
            c"(Z)V",
            native_system_ui_changed as *mut c_void,
        ),
        method(
            c"nativeProcessTextActions",
            c"(Ljava/lang/String;)V",
            text_services::native_process_text_actions as *mut c_void,
        ),
        method(
            c"nativeProcessTextResult",
            c"(JZLjava/lang/String;)V",
            text_services::native_process_text_result as *mut c_void,
        ),
        method(
            c"nativePermissionResult",
            c"(I)V",
            permissions::native_result as *mut c_void,
        ),
        method(
            c"nativeClipboardChanged",
            c"()V",
            clipboard::native_changed as *mut c_void,
        ),
        method(
            c"nativeNetworkChanged",
            c"(ZIZ)V",
            network::native_changed as *mut c_void,
        ),
        method(
            c"nativeActivityResult",
            c"(IILandroid/content/Intent;)V",
            activities::native_result as *mut c_void,
        ),
        method(
            c"nativeActivityAbandoned",
            c"(I)V",
            activities::native_abandoned as *mut c_void,
        ),
        method(
            c"nativeWebAuthResult",
            c"(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z",
            web_auth::native_result as *mut c_void,
        ),
        method(
            c"nativeWebAuthCancelled",
            c"(Ljava/lang/String;)V",
            web_auth::native_cancelled as *mut c_void,
        ),
        method(
            c"nativeIntent",
            c"(Landroid/content/Intent;)V",
            activities::native_intent as *mut c_void,
        ),
        method(
            c"nativeSpellCheckerAvailable",
            c"(Z)V",
            text_services::native_spell_checker_available as *mut c_void,
        ),
        method(
            c"nativeSpellingResults",
            c"(Ljava/lang/String;)V",
            text_services::native_spelling_results as *mut c_void,
        ),
        method(
            c"nativeKeyboardContent",
            c"(JLjava/lang/String;Ljava/lang/String;[B)Z",
            text_input::native_keyboard_content as *mut c_void,
        ),
        method(
            c"nativeAutofillFields",
            c"()V",
            text_input::native_autofill_fields as *mut c_void,
        ),
        method(
            c"nativeAutofill",
            c"(JLjava/lang/String;)V",
            text_input::native_autofill as *mut c_void,
        ),
        method(
            c"nativeAccessibilityState",
            c"(ZZ)V",
            accessibility::native_state as *mut c_void,
        ),
        method(
            c"nativeAccessibilityNode",
            c"(I)[B",
            accessibility::native_node as *mut c_void,
        ),
        method(
            c"nativeAccessibilityFocus",
            c"(Z)I",
            accessibility::native_focus as *mut c_void,
        ),
        method(
            c"nativeAccessibilityAction",
            c"(IIIIIZLjava/lang/String;)Z",
            accessibility::native_action as *mut c_void,
        ),
        method(
            c"nativeAccessibilityHover",
            c"(FFZ)V",
            accessibility::native_hover as *mut c_void,
        ),
        method(
            c"nativePlatformViewFocused",
            c"(J)V",
            platform_views::native_focused as *mut c_void,
        ),
        method(c"nativeWakeFrame", c"()V", native_wake_frame as *mut c_void),
        method(
            c"nativeMemoryWarning",
            c"()V",
            native_memory_warning as *mut c_void,
        ),
        method(c"nativeLifecycle", c"(I)V", native_lifecycle as *mut c_void),
        method(
            c"nativeWindowFocus",
            c"(Z)V",
            native_window_focus as *mut c_void,
        ),
        method(
            c"nativeEditingState",
            c"(JLjava/lang/String;IIII)V",
            text_input::native_editing_state as *mut c_void,
        ),
        method(
            c"nativeEditorAction",
            c"(JI)V",
            text_input::native_editor_action as *mut c_void,
        ),
        method(
            c"nativeKey",
            c"(ZIIIZII)Z",
            text_input::native_key as *mut c_void,
        ),
        method(
            c"nativeImeHorizontalKey",
            c"(JZZIZ)Z",
            text_input::native_ime_horizontal_key as *mut c_void,
        ),
        method(
            c"nativeBack",
            c"()Z",
            text_input::native_back as *mut c_void,
        ),
        method(
            c"nativeBackGesture",
            c"(IFFFI)Z",
            native_back_gesture as *mut c_void,
        ),
    ];
    // SAFETY: `vm` is valid for the duration of the call; every pointer
    // below comes from the JNI function tables it hands out, and the method
    // table outlives `RegisterNatives`.
    unsafe {
        let mut env: *mut c_void = std::ptr::null_mut();
        let Some(get_env) = (**vm).GetEnv else {
            return JNI_ERR;
        };
        if get_env(vm, &raw mut env, JNI_VERSION_1_6) != JNI_OK {
            return JNI_ERR;
        }
        let env = env.cast::<JNIEnv>();
        java::remember_vm(vm);
        // `native` finds it there.
        let _ = jni::JavaVM::from_raw(vm.cast());
        if !java::NATIVE.load(env, c"dev/incular/IncularNative", &methods) {
            return JNI_ERR;
        }
        #[cfg(feature = "media")]
        if !media::register(env) {
            return JNI_ERR;
        }
        #[cfg(feature = "store-review")]
        if !store_review::register(env) {
            return JNI_ERR;
        }
    }
    JNI_VERSION_1_6
}
