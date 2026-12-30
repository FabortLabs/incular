//! `MediaProjection`, which `dev.incular.screencapture` talks to in Kotlin. It
//! draws to the surface of a [`FrameReader`], so the frames never pass through
//! Java. Android captures once at a time.

use crate::{
    CaptureOptions, ScreenCapture, ScreenCaptureCapabilities, ScreenCaptureRequest, output::Output,
    pacer::Pacer,
};
use incular_android::native::{self, ActivityResult, activity, with_env};
use incular_platform::{
    CapabilitySupport::{Supported, Unsupported},
    PhysicalSize,
    device::{DeviceError, DeviceReply, post_to_ui_thread, spawn},
    permissions::Permission,
};
use incular_video::FrameReader;
use jni::{
    Env, NativeMethod, jni_sig, jni_str, native_method,
    objects::{JClass, JObject, JString, JValue},
    refs::Global,
    sys::{jint, jlong},
};
use std::cell::{Cell, RefCell};

pub(crate) const fn capabilities() -> ScreenCaptureCapabilities {
    ScreenCaptureCapabilities {
        start: Supported,
        other_apps: Supported,
        system_dialog: Supported,
        choose_display: Unsupported,
        // There is none in the picture.
        hide_pointer: Supported,
    }
}

type Reply = DeviceReply<Option<ScreenCapture>>;

/// The capture between the app and Kotlin, on the main thread, from the dialog
/// on.
struct Entry {
    id: jlong,
    /// Until it runs.
    starting: Option<Reply>,
    output: Output,
    pacer: Pacer,
    /// Keeps the surface that Android draws to.
    reader: Option<FrameReader>,
}

thread_local! {
    static CLASS: RefCell<Option<Global<JClass<'static>>>> = const { RefCell::new(None) };
    static CAPTURE: RefCell<Option<Entry>> = const { RefCell::new(None) };
    static NEXT: Cell<jlong> = const { Cell::new(0) };
}

pub(crate) fn answer(request: ScreenCaptureRequest) {
    match request {
        // Only the user chooses.
        ScreenCaptureRequest::Displays { reply } => reply.send(Err(DeviceError::Unsupported)),
        ScreenCaptureRequest::Start { options, reply } => {
            if options.display.is_some() {
                return reply.send(Err(DeviceError::Unsupported));
            }
            post_to_ui_thread(move || ask(&options, reply));
        }
    }
}

/// Runs `work` with the current activity and the Kotlin class. Main thread.
fn with_class<T>(
    work: impl for<'local> FnOnce(
        &mut Env<'local>,
        &JClass<'static>,
        &JObject<'local>,
    ) -> jni::errors::Result<T>,
) -> Result<T, DeviceError> {
    with_env(|env| {
        let Some(activity) = activity(env)? else {
            return Ok(None);
        };
        let class = class(env)?;
        work(env, &class, &activity).map(Some)
    })?
    .ok_or(DeviceError::Unavailable)
}

fn class(env: &mut Env<'_>) -> jni::errors::Result<Global<JClass<'static>>> {
    let known = CLASS.with_borrow(|class| {
        class
            .as_ref()
            .map(|class| env.new_global_ref(class))
            .transpose()
    })?;
    if let Some(class) = known {
        return Ok(class);
    }
    let class = load(env)?;
    let kept = env.new_global_ref(&class)?;
    CLASS.set(Some(kept));
    Ok(class)
}

#[allow(deprecated, reason = "code that jni's `native_method!` writes")]
fn load(env: &mut Env<'_>) -> jni::errors::Result<Global<JClass<'static>>> {
    const METHODS: [NativeMethod<'static>; 4] = [
        native_method! {
            static fn native_surface(capture: jlong, width: jint, height: jint) -> android.view.Surface,
            fn = native_surface,
        },
        native_method! {
            static fn native_started(capture: jlong),
            fn = native_started,
        },
        native_method! {
            static fn native_failed(capture: jlong, message: JString),
            fn = native_failed,
        },
        native_method! {
            static fn native_stopped(capture: jlong),
            fn = native_stopped,
        },
    ];
    let class = env.load_class(jni_str!("dev.incular.screencapture.ScreenCaptures"))?;
    // SAFETY: all are static methods of the class, with these signatures.
    unsafe { env.register_native_methods(&class, &METHODS)? };
    env.new_global_ref(&class)
}

/// Shows the dialog.
fn ask(options: &CaptureOptions, reply: Reply) {
    if CAPTURE.with_borrow(Option::is_some) {
        return reply.send(Err(DeviceError::Busy));
    }
    let is_declared = with_class(|env, class, activity| {
        env.call_static_method(
            class,
            jni_str!("isDeclared"),
            jni_sig!("(Landroid/content/Context;)Z"),
            &[JValue::Object(activity)],
        )?
        .z()
    });
    match is_declared {
        Ok(true) => {}
        Ok(false) => {
            return reply.send(Err(DeviceError::NotDeclared {
                permission: Permission::ScreenCapture,
                add: "the service dev.incular.screencapture.CaptureService and the \
                      FOREGROUND_SERVICE_MEDIA_PROJECTION permission to AndroidManifest.xml, as \
                      `cargo incular` does",
            }));
        }
        Err(error) => return reply.send(Err(error)),
    }
    let id = NEXT.replace(NEXT.get() + 1);
    let output = Output::new();
    CAPTURE.set(Some(Entry {
        id,
        starting: Some(reply),
        pacer: Pacer::new(output.clone(), options.interval()),
        output,
        reader: None,
    }));
    let allowed = native::start_activity_for_result(|env, activity| {
        let class = class(env)?;
        env.call_static_method(
            &class,
            jni_str!("consentIntent"),
            jni_sig!("(Landroid/content/Context;)Landroid/content/Intent;"),
            &[JValue::Object(activity)],
        )?
        .l()
    });
    // The future only says when the work ended.
    drop(spawn(async move {
        let allowed = allowed.await;
        post_to_ui_thread(move || start(id, allowed));
        Ok(())
    }));
}

/// The dialog has closed.
fn start(id: jlong, allowed: Result<ActivityResult, DeviceError>) {
    let result = match allowed {
        Ok(result) => result,
        Err(error) => return finish(id, |reply| reply.send(Err(error))),
    };
    let data = match &result.data {
        Some(data) if result.is_ok() => data,
        _ => return finish(id, |reply| reply.send(Ok(None))),
    };
    let started = with_class(|env, class, activity| {
        env.call_static_method(
            class,
            jni_str!("start"),
            jni_sig!("(Landroid/content/Context;JILandroid/content/Intent;)V"),
            &[
                JValue::Object(activity),
                JValue::Long(id),
                JValue::Int(result.code),
                JValue::Object(data.as_obj()),
            ],
        )?;
        Ok(())
    });
    if let Err(error) = started {
        finish(id, |reply| reply.send(Err(error)));
    }
}

/// Forgets a capture that does not start, and answers with `send`.
fn finish(id: jlong, send: impl FnOnce(Reply)) {
    if let Some(reply) = remove(id).and_then(|entry| entry.starting) {
        send(reply);
    }
}

fn remove(id: jlong) -> Option<Entry> {
    CAPTURE.with_borrow_mut(|capture| capture.take_if(|entry| entry.id == id))
}

/// Ends the capture when the app drops it.
struct Close(jlong);

impl Drop for Close {
    fn drop(&mut self) {
        let id = self.0;
        post_to_ui_thread(move || close(id));
    }
}

fn close(id: jlong) {
    // Its surface lives until Android draws no more to it.
    let Some(_entry) = remove(id) else {
        // It has stopped by itself.
        return;
    };
    let closed = with_env(|env| {
        let class = class(env)?;
        env.call_static_method(
            &class,
            jni_str!("stop"),
            jni_sig!("(J)V"),
            &[JValue::Long(id)],
        )?;
        Ok(())
    });
    if let Err(error) = closed {
        tracing::warn!("cannot end the screen capture: {error}");
    }
}

/// Makes the surface for pictures of a new size.
fn native_surface<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    capture: jlong,
    width: jint,
    height: jint,
) -> jni::errors::Result<JObject<'local>> {
    let pacer = CAPTURE.with_borrow(|known| {
        let entry = known.as_ref().filter(|entry| entry.id == capture)?;
        Some(entry.pacer.clone())
    });
    let Some(pacer) = pacer else {
        return Ok(JObject::null());
    };
    let side = |length: jint| u32::try_from(length).unwrap_or(0);
    let reader = FrameReader::rgb(PhysicalSize::new(side(width), side(height)), move |frame| {
        pacer.show(frame);
    });
    let made = reader.and_then(|reader| Ok((reader.window()?, reader)));
    let (window, reader) = match made {
        Ok(made) => made,
        Err(error) => {
            tracing::warn!("no surface to capture the screen to: {error}");
            return Ok(JObject::null());
        }
    };
    let replaced = CAPTURE.with_borrow_mut(|known| {
        let entry = known.as_mut().filter(|entry| entry.id == capture)?;
        entry.reader.replace(reader)
    });
    if let Some(replaced) = replaced {
        // Android draws to it until Kotlin, which called this, goes on.
        post_to_ui_thread(move || drop(replaced));
    }
    // SAFETY: the environment is this thread's, and the result is a local
    // reference of it.
    Ok(unsafe {
        let surface = window.to_surface(env.get_raw().cast());
        JObject::from_raw(env, surface.cast())
    })
}

fn native_started<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
    capture: jlong,
) -> jni::errors::Result<()> {
    let started = CAPTURE.with_borrow_mut(|known| {
        let entry = known.as_mut().filter(|entry| entry.id == capture)?;
        Some((entry.starting.take()?, entry.output.clone()))
    });
    if let Some((reply, output)) = started {
        reply.send(Ok(Some(ScreenCapture::new(output, Close(capture)))));
    }
    Ok(())
}

fn native_failed<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    capture: jlong,
    message: JString<'local>,
) -> jni::errors::Result<()> {
    // It has failed, whether or not the text can be read.
    let message = message.try_to_string(env).unwrap_or_default();
    finish(capture, |reply| {
        reply.send(Err(DeviceError::Platform { code: 0, message }));
    });
    Ok(())
}

/// The user ended it, or Android did, such as when the phone was locked.
fn native_stopped<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
    capture: jlong,
) -> jni::errors::Result<()> {
    if let Some(entry) = remove(capture) {
        entry.output.close();
    }
    Ok(())
}
