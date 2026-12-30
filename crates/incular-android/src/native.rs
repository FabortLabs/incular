//! Android's own objects, for crates that call its API: a JNI environment on
//! any thread, the current activity, the results of other activities and the
//! intents that open the app. An app reaches it as `incular::android::native`.
//!
//! ```no_run
//! use incular_android::native;
//! use jni::{jni_sig, jni_str, objects::JObject};
//!
//! // Lets the user pick a document.
//! let picked = native::start_activity_for_result(|env, _activity| {
//!     let action = env.new_string("android.intent.action.OPEN_DOCUMENT")?;
//!     env.new_object(
//!         jni_str!("android/content/Intent"),
//!         jni_sig!("(Ljava/lang/String;)V"),
//!         &[(&action).into()],
//!     )
//! });
//! ```

use crate::shell::activities;
use incular_platform::device::{DeviceError, DeviceEvents, DeviceFuture, on_ui_thread};
use jni::{
    Env, JavaVM, jni_sig, jni_str,
    objects::{JClassLoader, JObject, JThread},
    refs::Global,
};
use std::sync::Arc;

pub use jni;

/// An `android.content.Intent` that outlives the call it came with.
pub type Intent = Arc<Global<JObject<'static>>>;

/// How an activity opened by [`start_activity_for_result`] ended.
#[derive(Clone, Debug)]
pub struct ActivityResult {
    /// `Activity.RESULT_OK` is -1 and `RESULT_CANCELED`, which also stands for
    /// a user who went back, is 0. Other codes are up to the activity.
    pub code: i32,
    pub data: Option<Intent>,
}

impl ActivityResult {
    /// The code is `Activity.RESULT_OK`.
    #[must_use]
    pub const fn is_ok(&self) -> bool {
        self.code == -1
    }
}

/// Runs `work` with the JNI environment of this thread, which it attaches to
/// the Java machine if needed. Local references live until `work` returns, and
/// `Env::load_class` finds the app's classes on every thread.
///
/// # Errors
///
/// [`DeviceError::Unavailable`] before the activity started the app, and
/// [`DeviceError::Platform`] for JNI errors. A Java exception is cleared; its
/// class and message are in the error.
pub fn with_env<T>(
    work: impl FnOnce(&mut Env<'_>) -> jni::errors::Result<T>,
) -> Result<T, DeviceError> {
    let vm = JavaVM::singleton().map_err(|_| DeviceError::Unavailable)?;
    let is_attached = vm.is_thread_attached().map_err(java_error)?;
    vm.attach_current_thread(|env| {
        if !is_attached {
            use_app_classes(env)?;
        }
        work(env)
    })
    .map_err(java_error)
}

/// A thread that starts in native code would only find the system's classes.
fn use_app_classes(env: &mut Env<'_>) -> jni::errors::Result<()> {
    let context = application_context(env);
    let loader = env
        .call_method(
            &context,
            jni_str!("getClassLoader"),
            jni_sig!("()Ljava/lang/ClassLoader;"),
            &[],
        )?
        .l()?;
    let loader = env.cast_local::<JClassLoader>(loader)?;
    JThread::current_thread(env)?.set_context_class_loader(env, &loader)
}

/// Only inside [`with_env`], which fails before there is one.
pub(crate) fn application_context<'local>(env: &Env<'local>) -> JObject<'local> {
    let context = ndk_context::android_context().context();
    // SAFETY: the shell published a global reference to the application
    // context there, which it never deletes. `JObject` does not either.
    unsafe { JObject::from_raw(env, context.cast()) }
}

/// The activity on screen, or that was last. `None` when there is none, such
/// as after the user went back from the app. Only for code that runs on the UI
/// thread, where the activity cannot go away meanwhile; see [`on_activity`].
///
/// # Errors
///
/// JNI errors.
pub fn activity<'local>(env: &mut Env<'local>) -> jni::errors::Result<Option<JObject<'local>>> {
    let class = env.load_class(jni_str!("dev.incular.IncularNative"))?;
    let activity = env
        .call_static_method(
            class,
            jni_str!("currentActivity"),
            jni_sig!("()Landroid/app/Activity;"),
            &[],
        )?
        .l()?;
    Ok((!activity.is_null()).then_some(activity))
}

/// Runs `work` with the current activity on the UI thread, from any thread.
/// Answers [`DeviceError::Unavailable`] when there is no activity, and errors
/// like [`with_env`].
pub fn on_activity<T: Send + 'static>(
    work: impl for<'local> FnOnce(&mut Env<'local>, &JObject<'local>) -> jni::errors::Result<T>
    + Send
    + 'static,
) -> DeviceFuture<T> {
    on_ui_thread(|| {
        with_env(|env| match activity(env)? {
            Some(activity) => work(env, &activity).map(Some),
            None => Ok(None),
        })?
        .ok_or(DeviceError::Unavailable)
    })
}

/// Opens the activity of the intent that `make_intent` returns, and answers
/// when it closes. `make_intent` runs on the UI thread and gets the current
/// activity.
///
/// Answers [`DeviceError::Unavailable`] when no app can open the intent or
/// this app has no activity, and [`DeviceError::Stopped`] when the user closed
/// this app's activity meanwhile. The answer survives an activity that Android
/// recreates, but not a process that it ends.
pub fn start_activity_for_result(
    make_intent: impl for<'local> FnOnce(
        &mut Env<'local>,
        &JObject<'local>,
    ) -> jni::errors::Result<JObject<'local>>
    + Send
    + 'static,
) -> DeviceFuture<ActivityResult> {
    let (reply, answer) = DeviceFuture::channel();
    incular_platform::device::post_to_ui_thread(|| activities::open(make_intent, reply));
    answer
}

/// The intents that open the app: first the one that started it, then those
/// that reach it while it runs. Everyone who calls this gets the last 16 so far
/// and all that follow, so a page that is opened again sees the old ones again.
///
/// An intent that Android repeats, because it restores the app or the user
/// comes back to it from the list of recent apps, is left out.
pub fn intents() -> DeviceEvents<Intent> {
    activities::intents()
}

pub(crate) fn java_error(error: jni::errors::Error) -> DeviceError {
    DeviceError::Platform {
        code: 0,
        message: match error {
            jni::errors::Error::CaughtJavaException { name, msg, .. } => format!("{name}: {msg}"),
            error => error.to_string(),
        },
    }
}
