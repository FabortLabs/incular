//! Calls from Rust into the static methods of the shell's Kotlin objects,
//! `dev.incular.IncularNative` above all, always on the main thread.
//!
//! Strings cross as UTF-16 (`NewString`, `GetStringRegion`): JNI's "UTF"
//! functions use Java's modified UTF-8, which encodes emoji as surrogate
//! pairs that are not valid UTF-8.

#[cfg(feature = "media")]
use jni_sys::jobject;
use jni_sys::{
    JNI_OK, JNI_VERSION_1_6, JNIEnv, JNINativeMethod, JavaVM, jboolean, jbyteArray, jclass, jint,
    jintArray, jstring, jvalue,
};
use std::{
    ffi::{CStr, c_void},
    sync::atomic::{AtomicPtr, Ordering},
};

static VM: AtomicPtr<JavaVM> = AtomicPtr::new(std::ptr::null_mut());

/// `dev.incular.IncularNative`.
pub(super) static NATIVE: JavaClass = JavaClass::new();

/// A Kotlin object with static methods: a global reference, made at load time
/// on the main thread, whose class loader can find the app's classes.
pub(super) struct JavaClass(AtomicPtr<c_void>);

/// Remembers the VM for later calls.
///
/// # Safety
///
/// `vm` is valid.
pub(super) unsafe fn remember_vm(vm: *mut JavaVM) {
    VM.store(vm, Ordering::Release);
}

/// The calling thread's JNI environment.
pub(super) fn env() -> Option<*mut JNIEnv> {
    let vm = VM.load(Ordering::Acquire);
    if vm.is_null() {
        return None;
    }
    let mut env: *mut c_void = std::ptr::null_mut();
    // SAFETY: `vm` was valid when stored and lives for the process; every
    // caller runs on the main thread, which the VM attached.
    let status = unsafe { ((**vm).GetEnv?)(vm, &raw mut env, JNI_VERSION_1_6) };
    (status == JNI_OK && !env.is_null()).then(|| env.cast())
}

/// A Java argument.
pub(super) enum Arg<'a> {
    Int(i32),
    Long(i64),
    Bool(bool),
    Str(&'a str),
    OptionalStr(Option<&'a str>),
    Bytes(&'a [u8]),
    #[cfg(feature = "media")]
    Float(f32),
    /// A live reference.
    #[cfg(feature = "media")]
    Object(jobject),
}

/// What a static method returns.
enum Returns {
    Void,
    Bool,
    Int,
    String,
}

enum Value {
    Void,
    Bool(bool),
    Int(i32),
    String(Option<String>),
}

impl JavaClass {
    pub(super) const fn new() -> Self {
        Self(AtomicPtr::new(std::ptr::null_mut()))
    }

    /// Finds the class `name` and registers `methods` as its natives. Returns
    /// whether both worked.
    ///
    /// # Safety
    ///
    /// `env` is the calling thread's environment, inside `JNI_OnLoad`, and the
    /// functions have the signatures `methods` gives them.
    pub(super) unsafe fn load(
        &self,
        env: *mut JNIEnv,
        name: &CStr,
        methods: &[JNINativeMethod],
    ) -> bool {
        // SAFETY: guaranteed by the caller; the global reference lives as long
        // as the process, like the class.
        unsafe {
            let table = &**env;
            let (Some(find_class), Some(register), Some(new_global_ref)) =
                (table.FindClass, table.RegisterNatives, table.NewGlobalRef)
            else {
                return false;
            };
            let class = find_class(env, name.as_ptr());
            if class.is_null()
                || register(env, class, methods.as_ptr(), methods.len() as jint) != JNI_OK
            {
                return false;
            }
            self.0
                .store(new_global_ref(env, class).cast(), Ordering::Release);
        }
        true
    }

    #[cfg(any(feature = "media", feature = "store-review"))]
    pub(super) fn call_void(&self, name: &CStr, signature: &CStr, args: &[Arg<'_>]) {
        let _ = call(self, name, signature, args, Returns::Void);
    }
}

/// A row of a table of native methods.
pub(super) fn method(
    name: &'static CStr,
    signature: &'static CStr,
    function: *mut c_void,
) -> JNINativeMethod {
    JNINativeMethod {
        name: name.as_ptr().cast_mut(),
        signature: signature.as_ptr().cast_mut(),
        fnPtr: function,
    }
}

/// Calls the static method `name` of `class` with JNI signature `signature`.
/// A Java exception is logged and cleared, and the call reports nothing.
fn call(
    class: &JavaClass,
    name: &CStr,
    signature: &CStr,
    args: &[Arg<'_>],
    returns: Returns,
) -> Option<Value> {
    let env = env()?;
    let class: jclass = class.0.load(Ordering::Acquire).cast();
    if class.is_null() {
        return None;
    }
    // SAFETY: `env` is this thread's environment and `class` a live global
    // reference; every function comes from the env's table, local references
    // made here are deleted before returning, and the argument array
    // outlives the call.
    unsafe {
        let table = &**env;
        let method = (table.GetStaticMethodID?)(env, class, name.as_ptr(), signature.as_ptr());
        if method.is_null() {
            clear_exception(env);
            return None;
        }
        let mut locals = Vec::new();
        let values: Vec<jvalue> = args
            .iter()
            .map(|arg| match *arg {
                Arg::Int(value) => jvalue { i: value },
                Arg::Long(value) => jvalue { j: value },
                Arg::Bool(value) => jvalue {
                    z: jboolean::from(value),
                },
                #[cfg(feature = "media")]
                Arg::Float(value) => jvalue { f: value },
                #[cfg(feature = "media")]
                Arg::Object(value) => jvalue { l: value },
                Arg::OptionalStr(None) => jvalue {
                    l: std::ptr::null_mut(),
                },
                Arg::Str(value) | Arg::OptionalStr(Some(value)) => {
                    let string = new_string(env, value);
                    locals.push(string);
                    jvalue { l: string }
                }
                Arg::Bytes(value) => {
                    let array = new_bytes(env, value);
                    locals.push(array);
                    jvalue { l: array }
                }
            })
            .collect();
        let value = match returns {
            Returns::Void => {
                (table.CallStaticVoidMethodA?)(env, class, method, values.as_ptr());
                Value::Void
            }
            Returns::Bool => Value::Bool(
                (table.CallStaticBooleanMethodA?)(env, class, method, values.as_ptr()) != 0,
            ),
            Returns::Int => Value::Int((table.CallStaticIntMethodA?)(
                env,
                class,
                method,
                values.as_ptr(),
            )),
            Returns::String => {
                let string = (table.CallStaticObjectMethodA?)(env, class, method, values.as_ptr());
                let text = string_from_java(env, string);
                locals.push(string);
                Value::String(text)
            }
        };
        if let Some(delete) = table.DeleteLocalRef {
            for local in locals.into_iter().filter(|local| !local.is_null()) {
                delete(env, local);
            }
        }
        if clear_exception(env) {
            return None;
        }
        Some(value)
    }
}

// These call `IncularNative`.

pub(super) fn call_void(name: &CStr, signature: &CStr, args: &[Arg<'_>]) {
    let _ = call(&NATIVE, name, signature, args, Returns::Void);
}

pub(super) fn call_bool(name: &CStr, signature: &CStr, args: &[Arg<'_>]) -> bool {
    matches!(
        call(&NATIVE, name, signature, args, Returns::Bool),
        Some(Value::Bool(true))
    )
}

pub(super) fn call_string(name: &CStr, signature: &CStr, args: &[Arg<'_>]) -> Option<String> {
    match call(&NATIVE, name, signature, args, Returns::String)? {
        Value::String(text) => text,
        Value::Void | Value::Bool(_) | Value::Int(_) => None,
    }
}

pub(super) fn call_int(name: &CStr, signature: &CStr, args: &[Arg<'_>]) -> Option<i32> {
    match call(&NATIVE, name, signature, args, Returns::Int)? {
        Value::Int(value) => Some(value),
        Value::Void | Value::Bool(_) | Value::String(_) => None,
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

/// A new local `java.lang.String`, or null on failure.
///
/// # Safety
///
/// `env` is the calling thread's environment.
unsafe fn new_string(env: *mut JNIEnv, text: &str) -> jstring {
    let units: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: guaranteed by the caller; `units` outlives the call.
    unsafe {
        (**env).NewString.map_or(std::ptr::null_mut(), |new| {
            new(env, units.as_ptr(), units.len() as jint)
        })
    }
}

/// A new local `byte[]`, or null on failure.
///
/// # Safety
///
/// `env` is the calling thread's environment.
pub(super) unsafe fn new_bytes(env: *mut JNIEnv, bytes: &[u8]) -> jbyteArray {
    let Ok(length) = jint::try_from(bytes.len()) else {
        return std::ptr::null_mut();
    };
    // SAFETY: guaranteed by the caller; `bytes` holds `length` bytes, with
    // the same layout as Java's signed ones, and outlives the call.
    unsafe {
        let table = &**env;
        let (Some(new), Some(copy)) = (table.NewByteArray, table.SetByteArrayRegion) else {
            return std::ptr::null_mut();
        };
        let array = new(env, length);
        if !array.is_null() {
            copy(env, array, 0, length, bytes.as_ptr().cast());
        }
        array
    }
}

/// Copies a Java string, or returns `None` for null or on a JNI failure.
///
/// # Safety
///
/// `env` is the calling thread's environment and `string` null or a valid
/// `java.lang.String` reference.
pub(super) unsafe fn string_from_java(env: *mut JNIEnv, string: jstring) -> Option<String> {
    if string.is_null() {
        return None;
    }
    // SAFETY: guaranteed by the caller; the buffer holds `length` units.
    unsafe {
        let table = &**env;
        let length = (table.GetStringLength?)(env, string);
        let mut units = vec![0_u16; usize::try_from(length).ok()?];
        (table.GetStringRegion?)(env, string, 0, length, units.as_mut_ptr());
        Some(String::from_utf16_lossy(&units))
    }
}

/// Copies a Java `int[]`; empty for null or on a JNI failure.
///
/// # Safety
///
/// `env` is the calling thread's environment and `array` null or a valid
/// `int[]` reference.
pub(super) unsafe fn ints_from_java(env: *mut JNIEnv, array: jintArray) -> Vec<jint> {
    if array.is_null() {
        return Vec::new();
    }
    // SAFETY: guaranteed by the caller; the buffer holds `length` values.
    unsafe {
        let table = &**env;
        let (Some(length), Some(copy)) = (table.GetArrayLength, table.GetIntArrayRegion) else {
            return Vec::new();
        };
        let length = length(env, array);
        let mut values = vec![0; usize::try_from(length).unwrap_or(0)];
        copy(env, array, 0, length, values.as_mut_ptr());
        values
    }
}

/// Copies a Java `byte[]`; empty for null or on a JNI failure.
///
/// # Safety
///
/// `env` is the calling thread's environment and `array` null or a valid
/// `byte[]` reference.
pub(super) unsafe fn bytes_from_java(env: *mut JNIEnv, array: jbyteArray) -> Vec<u8> {
    if array.is_null() {
        return Vec::new();
    }
    // SAFETY: guaranteed by the caller; the buffer holds `length` bytes, and
    // Java's signed bytes have the same layout as `u8`.
    unsafe {
        let table = &**env;
        let (Some(length), Some(copy)) = (table.GetArrayLength, table.GetByteArrayRegion) else {
            return Vec::new();
        };
        let length = length(env, array);
        let mut values = vec![0_u8; usize::try_from(length).unwrap_or(0)];
        copy(env, array, 0, length, values.as_mut_ptr().cast());
        values
    }
}
