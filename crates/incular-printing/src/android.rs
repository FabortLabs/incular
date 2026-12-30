//! `dev.incular.printing.Printing` in Kotlin talks to Android; this calls it
//! on the main thread, writes the PDF where it says and gets the outcome.

use crate::{PrintCapabilities, PrintJob, PrintOutcome, PrintRequest, outcome::android_state};
use incular_android::native::{activity, with_env};
use incular_platform::{
    CapabilitySupport::Supported,
    device::{DeviceError, DeviceReply, post_to_ui_thread},
};
use jni::{
    Env, NativeMethod, jni_sig, jni_str, native_method,
    objects::{JClass, JValue},
    sys::{jboolean, jint, jlong},
};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Write as _},
    os::fd::BorrowedFd,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicI64, Ordering},
    },
};

pub(crate) const CAPABILITIES: PrintCapabilities = PrintCapabilities {
    print: Supported,
    reports_outcome: Supported,
};

struct Open {
    job: PrintJob,
    reply: DeviceReply<PrintOutcome>,
}

/// The jobs whose windows are open. Android asks for the PDF on a thread of
/// the Kotlin half, and for each preview again.
static OPEN: Mutex<BTreeMap<jlong, Open>> = Mutex::new(BTreeMap::new());

fn open_jobs() -> MutexGuard<'static, BTreeMap<jlong, Open>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn answer(request: PrintRequest) {
    static NEXT: AtomicI64 = AtomicI64::new(0);
    let PrintRequest::Print { job, reply } = request;
    post_to_ui_thread(move || {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = job.name().to_owned();
        // First, because Android may ask for the PDF at once.
        open_jobs().insert(id, Open { job, reply });
        if let Err(error) = open_window(id, &name) {
            finish(id, Err(error));
        }
    });
}

/// Main thread.
fn open_window(id: jlong, name: &str) -> Result<(), DeviceError> {
    let is_open = with_env(|env| {
        let Some(activity) = activity(env)? else {
            return Ok(false);
        };
        let class = load(env)?;
        let name = env.new_string(name)?;
        env.call_static_method(
            class,
            jni_str!("open"),
            jni_sig!("(Landroid/app/Activity;JLjava/lang/String;)Z"),
            &[
                JValue::Object(&activity),
                JValue::Long(id),
                JValue::Object(&name),
            ],
        )?
        .z()
    })?;
    is_open.then_some(()).ok_or(DeviceError::Unavailable)
}

#[allow(deprecated, reason = "code that jni's `native_method!` writes")]
fn load<'local>(env: &mut Env<'local>) -> jni::errors::Result<JClass<'local>> {
    const METHODS: [NativeMethod<'static>; 2] = [
        native_method! {
            static fn native_write(id: jlong, file: jint) -> jboolean,
            fn = native_write,
        },
        native_method! {
            static fn native_finished(id: jlong, state: jint),
            fn = native_finished,
        },
    ];
    let class = env.load_class(jni_str!("dev.incular.printing.Printing"))?;
    // SAFETY: both are static methods of the class, with these signatures.
    // Java allows to register them again.
    unsafe { env.register_native_methods(&class, &METHODS)? };
    Ok(class)
}

fn finish(id: jlong, result: Result<PrintOutcome, DeviceError>) {
    let open = open_jobs().remove(&id);
    if let Some(open) = open {
        open.reply.send(result);
    }
}

/// Copies the PDF to a file of Android's. On a thread that may wait.
fn native_write<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
    id: jlong,
    file: jint,
) -> jni::errors::Result<jboolean> {
    // Out of the lock: Android may read slowly.
    let job = open_jobs().get(&id).map(|open| open.job.clone());
    let is_written = job.is_some_and(|job| write(&job, file).is_ok());
    Ok(is_written)
}

fn write(job: &PrintJob, file: jint) -> io::Result<()> {
    // SAFETY: the Kotlin half keeps the file open during this call.
    let file = unsafe { BorrowedFd::borrow_raw(file) };
    File::from(file.try_clone_to_owned()?).write_all(job.pdf())
}

fn native_finished<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
    id: jlong,
    state: jint,
) -> jni::errors::Result<()> {
    finish(id, android_state(state));
    Ok(())
}
