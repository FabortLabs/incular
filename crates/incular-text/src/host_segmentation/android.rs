//! Boundaries from `android.icu.text.BreakIterator` (Android 7.0, API level
//! 24, or later), the ICU that Android ships with its dictionaries, called
//! through JNI.
//!
//! Text can be laid out on any thread. A thread the VM doesn't know is
//! attached on its first call and detached when it exits.

use std::{cell::RefCell, ffi::c_void, ptr, sync::OnceLock};

use jni_sys::{
    JNI_EDETACHED, JNI_OK, JNI_VERSION_1_6, JNIEnv, JavaVM, jclass, jint, jmethodID, jvalue,
};

use super::Unit;

/// `BreakIterator.DONE`, which `next()` returns after the last boundary.
const DONE: jint = -1;

/// The class and the methods a segmentation calls.
struct BreakIterator {
    /// A global reference, valid on every thread for the process' life.
    class: jclass,
    word_instance: jmethodID,
    line_instance: jmethodID,
    set_text: jmethodID,
    next: jmethodID,
}

// SAFETY: a global reference and method IDs may be used from any thread.
unsafe impl Send for BreakIterator {}
// SAFETY: as above; nothing in it changes after the lookup.
unsafe impl Sync for BreakIterator {}

/// `None` when the class or a method is missing, before Android 7.0.
static BREAK_ITERATOR: OnceLock<Option<BreakIterator>> = OnceLock::new();

/// Detaches a thread that [`with_env`] attached when the thread exits.
struct Attached(*mut JavaVM);

impl Drop for Attached {
    fn drop(&mut self) {
        // SAFETY: the VM lives for the process, and this thread attached
        // itself and still runs.
        unsafe {
            if let Some(detach) = (**self.0).DetachCurrentThread {
                detach(self.0);
            }
        }
    }
}

thread_local! {
    static ATTACHED: RefCell<Option<Attached>> = const { RefCell::new(None) };
}

pub(super) fn boundaries(text: &str, unit: Unit) -> Option<Vec<usize>> {
    // SAFETY: `with_env` passes the calling thread's environment.
    with_env(|env| unsafe { segment(env, text, unit) })
}

/// Runs `f` with the calling thread's JNI environment, attaching the thread
/// first if the VM doesn't know it.
fn with_env<T>(f: impl FnOnce(*mut JNIEnv) -> Option<T>) -> Option<T> {
    // The Android shell publishes the VM through `ndk-context` when its
    // activity is created, before any text is laid out.
    let vm: *mut JavaVM = ndk_context::android_context().vm().cast();
    if vm.is_null() {
        return None;
    }
    let mut env: *mut c_void = ptr::null_mut();
    // SAFETY: `vm` is the process' VM, which lives as long as the process.
    let status = unsafe { ((**vm).GetEnv?)(vm, &raw mut env, JNI_VERSION_1_6) };
    if status == JNI_OK && !env.is_null() {
        return f(env.cast());
    }
    if status != JNI_EDETACHED {
        return None;
    }
    // SAFETY: as above; null arguments attach with the default thread name
    // and group.
    let status = unsafe { ((**vm).AttachCurrentThread?)(vm, &raw mut env, ptr::null_mut()) };
    if status != JNI_OK || env.is_null() {
        return None;
    }
    if ATTACHED
        .try_with(|attached| *attached.borrow_mut() = Some(Attached(vm)))
        .is_ok()
    {
        return f(env.cast());
    }
    // The thread is already exiting, so detach again right away.
    let result = f(env.cast());
    drop(Attached(vm));
    result
}

/// Segments `text` in a local reference frame of its own, so a thread that
/// never returns to Java doesn't keep the references alive.
///
/// # Safety
///
/// `env` is the calling thread's environment.
unsafe fn segment(env: *mut JNIEnv, text: &str, unit: Unit) -> Option<Vec<usize>> {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let table = &**env;
        let (Some(push), Some(pop)) = (table.PushLocalFrame, table.PopLocalFrame) else {
            return None;
        };
        if push(env, 4) != JNI_OK {
            clear_exception(env);
            return None;
        }
        let breaks = BREAK_ITERATOR
            .get_or_init(|| lookup(env))
            .as_ref()
            .and_then(|iterator| iterate(env, iterator, text, unit));
        pop(env, ptr::null_mut());
        breaks
    }
}

/// Finds `android.icu.text.BreakIterator` and the methods [`iterate`] calls.
///
/// # Safety
///
/// `env` is the calling thread's environment.
unsafe fn lookup(env: *mut JNIEnv) -> Option<BreakIterator> {
    // SAFETY: guaranteed by the caller; the class name is NUL-terminated.
    unsafe {
        let table = &**env;
        let local = (table.FindClass?)(env, c"android/icu/text/BreakIterator".as_ptr());
        if clear_exception(env) || local.is_null() {
            return None;
        }
        let class = (table.NewGlobalRef?)(env, local);
        if class.is_null() {
            return None;
        }
        let found = methods(env, class);
        if found.is_none()
            && let Some(delete) = table.DeleteGlobalRef
        {
            delete(env, class);
        }
        found
    }
}

/// # Safety
///
/// `env` is the calling thread's environment and `class` a global
/// reference to `android.icu.text.BreakIterator`.
unsafe fn methods(env: *mut JNIEnv, class: jclass) -> Option<BreakIterator> {
    // SAFETY: guaranteed by the caller; names and signatures are
    // NUL-terminated.
    unsafe {
        let table = &**env;
        let (get_static, get) = (table.GetStaticMethodID?, table.GetMethodID?);
        let method = |id: jmethodID| (!clear_exception(env) && !id.is_null()).then_some(id);
        let factory = c"()Landroid/icu/text/BreakIterator;".as_ptr();
        Some(BreakIterator {
            class,
            word_instance: method(get_static(env, class, c"getWordInstance".as_ptr(), factory))?,
            line_instance: method(get_static(env, class, c"getLineInstance".as_ptr(), factory))?,
            set_text: method(get(
                env,
                class,
                c"setText".as_ptr(),
                c"(Ljava/lang/String;)V".as_ptr(),
            ))?,
            next: method(get(env, class, c"next".as_ptr(), c"()I".as_ptr()))?,
        })
    }
}

/// Collects every boundary of a new word or line iterator over `text`.
///
/// # Safety
///
/// `env` is the calling thread's environment, inside a local frame that
/// holds the references made here.
unsafe fn iterate(
    env: *mut JNIEnv,
    iterator: &BreakIterator,
    text: &str,
    unit: Unit,
) -> Option<Vec<usize>> {
    let factory = match unit {
        Unit::Word => iterator.word_instance,
        Unit::Line => iterator.line_instance,
    };
    let units: Vec<u16> = text.encode_utf16().collect();
    let length = jint::try_from(units.len()).ok()?;
    // SAFETY: guaranteed by the caller; `units` outlives `NewString`, the
    // methods take the arguments their signatures name and none is passed
    // to the methods without any.
    unsafe {
        let table = &**env;
        let instance = (table.CallStaticObjectMethodA?)(env, iterator.class, factory, ptr::null());
        if clear_exception(env) || instance.is_null() {
            return None;
        }
        let string = (table.NewString?)(env, units.as_ptr(), length);
        if clear_exception(env) || string.is_null() {
            return None;
        }
        (table.CallVoidMethodA?)(env, instance, iterator.set_text, &jvalue { l: string });
        if clear_exception(env) {
            return None;
        }
        // After `setText` the iterator stands at the first boundary, 0.
        let call_int = table.CallIntMethodA?;
        let mut utf16 = Vec::new();
        loop {
            let offset = call_int(env, instance, iterator.next, ptr::null());
            if clear_exception(env) {
                return None;
            }
            let Ok(offset) = usize::try_from(offset) else {
                debug_assert_eq!(offset, DONE);
                break;
            };
            utf16.push(offset);
        }
        Some(super::utf8_offsets(text, utf16))
    }
}

/// Logs and clears a pending Java exception; returns whether there was one.
///
/// # Safety
///
/// `env` is the calling thread's environment.
unsafe fn clear_exception(env: *mut JNIEnv) -> bool {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let table = &**env;
        let pending = table.ExceptionCheck.is_some_and(|check| check(env) != 0);
        if pending {
            if let Some(describe) = table.ExceptionDescribe {
                describe(env);
            }
            if let Some(clear) = table.ExceptionClear {
                clear(env);
            }
        }
        pending
    }
}
