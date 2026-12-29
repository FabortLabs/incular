//! The few functions of GStreamer that a player needs, loaded when the first
//! player opens. Nothing links to GStreamer, so applications build without its
//! headers and start on systems without it.

use std::{
    ffi::{CStr, CString, c_char, c_double, c_int, c_uint, c_void},
    ptr::{NonNull, null_mut},
    sync::OnceLock,
};

use libloading::os::unix::Library;

/// `GstElement`, `GstBus` and other `GObject`s.
pub(super) type Object = *mut c_void;

pub(super) const STATE_NULL: c_int = 1;
pub(super) const STATE_PAUSED: c_int = 3;
pub(super) const STATE_PLAYING: c_int = 4;
pub(super) const STATE_CHANGE_NO_PREROLL: c_int = 3;

pub(super) const FORMAT_TIME: c_int = 3;
pub(super) const FORMAT_PERCENT: c_int = 5;
/// `GST_FORMAT_PERCENT_MAX`.
pub(super) const PERCENT_MAX: i64 = 1_000_000;
pub(super) const SEEK_FLUSH_ACCURATE: c_int = 1 | 2;
pub(super) const SEEK_TYPE_NONE: c_int = 0;
pub(super) const SEEK_TYPE_SET: c_int = 1;

pub(super) const MESSAGE_EOS: c_uint = 1;
pub(super) const MESSAGE_ERROR: c_uint = 1 << 1;
pub(super) const MESSAGE_BUFFERING: c_uint = 1 << 5;
pub(super) const MESSAGE_ASYNC_DONE: c_uint = 1 << 21;

const TYPE_STRING: usize = 16 << 2;
const MAP_READ: c_int = 1;

/// `GError`.
#[repr(C)]
pub(super) struct Error {
    domain: u32,
    code: c_int,
    message: *mut c_char,
}

/// `GstMiniObject`, the start of messages, samples and buffers.
#[repr(C)]
struct MiniObject {
    kind: usize,
    counts: [c_int; 3],
    flags: c_uint,
    functions: [*mut c_void; 3],
    private: c_uint,
    private_pointer: *mut c_void,
}

/// The public start of `GstMessage`.
#[repr(C)]
pub(super) struct Message {
    object: MiniObject,
    pub(super) kind: c_uint,
    timestamp: u64,
    pub(super) source: Object,
}

/// `GstMapInfo`.
#[repr(C)]
pub(super) struct MapInfo {
    memory: *mut c_void,
    flags: c_int,
    data: *mut u8,
    size: usize,
    max_size: usize,
    user_data: [*mut c_void; 4],
    reserved: [*mut c_void; 4],
}

/// `GstAppSinkCallbacks`.
#[repr(C)]
pub(super) struct SinkCallbacks {
    pub(super) ended: Option<unsafe extern "C" fn(Object, *mut c_void)>,
    pub(super) preroll: Option<unsafe extern "C" fn(Object, *mut c_void) -> c_int>,
    pub(super) sample: Option<unsafe extern "C" fn(Object, *mut c_void) -> c_int>,
    pub(super) reserved: [*mut c_void; 4],
}

pub(super) type BusHandler = unsafe extern "C" fn(Object, *mut Message, *mut c_void) -> c_int;

macro_rules! functions {
    ($($library:ident { $($name:ident: $type:ty,)* })*) => {
        /// The loaded functions, by their C names.
        pub(super) struct Gst { $($(pub(super) $name: $type,)*)* }

        impl Gst {
            fn open() -> Result<Self, libloading::Error> {
                // SAFETY: opening these libraries runs no code but their own
                // initializers, and each function has the type its header
                // gives it. The libraries are never closed.
                unsafe {
                    $(let $library = load(lib::$library)?;)*
                    Ok(Self { $($($name: *$library.get::<$type>(stringify!($name).as_bytes())?,)*)* })
                }
            }
        }
    };
}

mod lib {
    #![allow(non_upper_case_globals, reason = "named as the macro's groups")]
    pub(super) const glib: &str = "libglib-2.0.so.0";
    pub(super) const gobject: &str = "libgobject-2.0.so.0";
    pub(super) const gstreamer: &str = "libgstreamer-1.0.so.0";
    pub(super) const app: &str = "libgstapp-1.0.so.0";
}

/// # Safety
///
/// As [`Library::new`].
unsafe fn load(name: &str) -> Result<std::mem::ManuallyDrop<Library>, libloading::Error> {
    // SAFETY: guaranteed by the caller.
    unsafe { Library::new(name) }.map(std::mem::ManuallyDrop::new)
}

functions! {
    glib {
        g_error_free: unsafe extern "C" fn(*mut Error),
        g_free: unsafe extern "C" fn(*mut c_void),
    }
    gobject {
        g_object_set: unsafe extern "C" fn(Object, *const c_char, ...),
        g_object_class_find_property: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
        g_signal_connect_data: unsafe extern "C" fn(
            Object, *const c_char, *const c_void, *mut c_void, *const c_void, c_int,
        ) -> std::ffi::c_ulong,
    }
    gstreamer {
        gst_init_check: unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char, *mut *mut Error) -> c_int,
        gst_element_factory_make: unsafe extern "C" fn(*const c_char, *const c_char) -> Object,
        gst_util_set_object_arg: unsafe extern "C" fn(Object, *const c_char, *const c_char),
        gst_object_ref_sink: unsafe extern "C" fn(Object) -> Object,
        gst_object_unref: unsafe extern "C" fn(Object),
        gst_mini_object_unref: unsafe extern "C" fn(*mut c_void),
        gst_filename_to_uri: unsafe extern "C" fn(*const c_char, *mut *mut Error) -> *mut c_char,
        gst_element_set_state: unsafe extern "C" fn(Object, c_int) -> c_int,
        gst_element_query_position: unsafe extern "C" fn(Object, c_int, *mut i64) -> c_int,
        gst_element_query_duration: unsafe extern "C" fn(Object, c_int, *mut i64) -> c_int,
        gst_element_query: unsafe extern "C" fn(Object, *mut c_void) -> c_int,
        gst_query_new_buffering: unsafe extern "C" fn(c_int) -> *mut c_void,
        gst_query_parse_buffering_range: unsafe extern "C" fn(
            *mut c_void, *mut c_int, *mut i64, *mut i64, *mut i64,
        ),
        gst_element_seek: unsafe extern "C" fn(
            Object, c_double, c_int, c_int, c_int, i64, c_int, i64,
        ) -> c_int,
        gst_element_get_bus: unsafe extern "C" fn(Object) -> Object,
        gst_bus_set_sync_handler: unsafe extern "C" fn(
            Object, Option<BusHandler>, *mut c_void, *const c_void,
        ),
        gst_message_parse_error: unsafe extern "C" fn(*mut Message, *mut *mut Error, *mut *mut c_char),
        gst_message_parse_buffering: unsafe extern "C" fn(*mut Message, *mut c_int),
        gst_caps_get_structure: unsafe extern "C" fn(*mut c_void, c_uint) -> *mut c_void,
        gst_structure_new_empty: unsafe extern "C" fn(*const c_char) -> *mut c_void,
        gst_structure_set: unsafe extern "C" fn(*mut c_void, *const c_char, ...),
        gst_structure_free: unsafe extern "C" fn(*mut c_void),
        gst_structure_get_int: unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_int) -> c_int,
        gst_sample_get_buffer: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
        gst_sample_get_caps: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
        gst_buffer_map: unsafe extern "C" fn(*mut c_void, *mut MapInfo, c_int) -> c_int,
        gst_buffer_unmap: unsafe extern "C" fn(*mut c_void, *mut MapInfo),
    }
    app {
        gst_app_sink_set_callbacks: unsafe extern "C" fn(
            Object, *mut SinkCallbacks, *mut c_void, *const c_void,
        ),
        gst_app_sink_pull_preroll: unsafe extern "C" fn(Object) -> *mut c_void,
        gst_app_sink_pull_sample: unsafe extern "C" fn(Object) -> *mut c_void,
    }
}

impl Gst {
    /// Loads and starts GStreamer once. The first start on a system looks
    /// through its plugins, which takes a while: not for the UI thread.
    pub(super) fn get() -> Result<&'static Self, String> {
        static GST: OnceLock<Result<Gst, String>> = OnceLock::new();
        let loaded = GST.get_or_init(|| {
            let gst = Self::open().map_err(|error| {
                format!("playback needs GStreamer 1.x and its base plugins, which cannot be loaded: {error}")
            })?;
            let mut error = null_mut();
            // SAFETY: no arguments to parse, and `error` is written on failure.
            let started = unsafe { (gst.gst_init_check)(null_mut(), null_mut(), &mut error) };
            if started == 0 {
                return Err(gst.take_error(error));
            }
            Ok(gst)
        });
        loaded.as_ref().map_err(Clone::clone)
    }

    fn take_error(&self, error: *mut Error) -> String {
        if error.is_null() {
            return "unknown error".to_owned();
        }
        // SAFETY: a `GError` handed to us, freed once.
        unsafe {
            let message = CStr::from_ptr((*error).message)
                .to_string_lossy()
                .into_owned();
            (self.g_error_free)(error);
            message
        }
    }

    /// Makes an element that this function's caller owns, or `None` when the
    /// plugin is not installed.
    pub(super) fn element(&self, name: &CStr) -> Option<Object> {
        // SAFETY: the reference is floating until `gst_object_ref_sink`.
        unsafe {
            let element = (self.gst_element_factory_make)(name.as_ptr(), std::ptr::null());
            (!element.is_null()).then(|| (self.gst_object_ref_sink)(element))
        }
    }

    pub(super) fn has_property(&self, object: Object, name: &CStr) -> bool {
        // SAFETY: every `GObject` starts with a pointer to its class.
        unsafe {
            let class = *object.cast::<*mut c_void>();
            !(self.g_object_class_find_property)(class, name.as_ptr()).is_null()
        }
    }

    /// Sets a property from its text, as `gst-launch` does.
    pub(super) fn set(&self, object: Object, name: &CStr, value: &CStr) {
        // SAFETY: a live object; unknown names and values only log.
        unsafe { (self.gst_util_set_object_arg)(object, name.as_ptr(), value.as_ptr()) }
    }

    pub(super) fn file_uri(&self, path: &CStr) -> Result<CString, String> {
        let mut error = null_mut();
        // SAFETY: the returned string is copied, then freed once.
        unsafe {
            let uri = (self.gst_filename_to_uri)(path.as_ptr(), &mut error);
            if uri.is_null() {
                return Err(self.take_error(error));
            }
            let copy = CStr::from_ptr(uri).to_owned();
            (self.g_free)(uri.cast());
            Ok(copy)
        }
    }

    /// What an error message says.
    ///
    /// # Safety
    ///
    /// `message` is a live message of kind [`MESSAGE_ERROR`].
    pub(super) unsafe fn error_text(&self, message: *mut Message) -> String {
        let mut error = null_mut();
        // SAFETY: guaranteed by the caller. The details are not asked for.
        unsafe { (self.gst_message_parse_error)(message, &mut error, null_mut()) };
        self.take_error(error)
    }

    /// Sends `headers` with the requests of a source that knows how.
    pub(super) fn set_headers(&self, source: Object, headers: &[(CString, CString)]) {
        for (name, value) in headers {
            if name.as_bytes().eq_ignore_ascii_case(b"user-agent")
                && self.has_property(source, c"user-agent")
            {
                self.set_string(source, c"user-agent", value);
            }
        }
        if !self.has_property(source, c"extra-headers") {
            return;
        }
        // SAFETY: the variadic calls end with a null name, and pass the types
        // that they announce. The property copies the structure.
        unsafe {
            let fields = (self.gst_structure_new_empty)(c"extra-headers".as_ptr());
            for (name, value) in headers {
                (self.gst_structure_set)(
                    fields,
                    name.as_ptr(),
                    TYPE_STRING,
                    value.as_ptr(),
                    null_mut::<c_char>(),
                );
            }
            (self.g_object_set)(
                source,
                c"extra-headers".as_ptr(),
                fields,
                null_mut::<c_char>(),
            );
            (self.gst_structure_free)(fields);
        }
    }

    pub(super) fn set_string(&self, object: Object, name: &CStr, value: &CStr) {
        // SAFETY: a property that takes a string, and the null that ends the
        // list.
        unsafe {
            (self.g_object_set)(object, name.as_ptr(), value.as_ptr(), null_mut::<c_char>());
        }
    }

    /// Sets a property that holds an element or caps, which takes its own
    /// reference.
    pub(super) fn set_pointer(&self, object: Object, name: &CStr, value: *mut c_void) {
        // SAFETY: as above, with a live value of the property's type.
        unsafe { (self.g_object_set)(object, name.as_ptr(), value, null_mut::<c_char>()) }
    }

    pub(super) fn set_double(&self, object: Object, name: &CStr, value: f64) {
        // SAFETY: as above.
        unsafe { (self.g_object_set)(object, name.as_ptr(), value, null_mut::<c_char>()) }
    }
}

/// A decoded frame in tightly packed RGBA.
pub(super) struct Frame {
    gst: &'static Gst,
    sample: NonNull<c_void>,
    pub(super) width: u32,
    pub(super) height: u32,
}

// SAFETY: samples are counted atomically, and this one is only read.
unsafe impl Send for Frame {}

impl Frame {
    /// Takes over a sample of `video/x-raw,format=RGBA`.
    pub(super) fn new(gst: &'static Gst, sample: *mut c_void) -> Option<Self> {
        let mut frame = Self {
            gst,
            sample: NonNull::new(sample)?,
            width: 0,
            height: 0,
        };
        let (mut width, mut height) = (0, 0);
        // SAFETY: the caps belong to the sample, which is alive.
        unsafe {
            let caps = (gst.gst_sample_get_caps)(sample);
            if caps.is_null() {
                return None;
            }
            let fields = (gst.gst_caps_get_structure)(caps, 0);
            (gst.gst_structure_get_int)(fields, c"width".as_ptr(), &mut width);
            (gst.gst_structure_get_int)(fields, c"height".as_ptr(), &mut height);
        }
        frame.width = u32::try_from(width).ok().filter(|width| *width > 0)?;
        frame.height = u32::try_from(height).ok().filter(|height| *height > 0)?;
        Some(frame)
    }

    /// Lends the pixels, if there are as many as the size asks for.
    pub(super) fn read<T>(&self, read: impl FnOnce(&[u8]) -> T) -> Option<T> {
        let needed = self.width as usize * self.height as usize * 4;
        // SAFETY: the buffer belongs to the sample. The slice ends before the
        // buffer is unmapped, and `MapInfo` is plain data that the call fills.
        unsafe {
            let buffer = (self.gst.gst_sample_get_buffer)(self.sample.as_ptr());
            let mut map: MapInfo = std::mem::zeroed();
            if buffer.is_null() || (self.gst.gst_buffer_map)(buffer, &mut map, MAP_READ) == 0 {
                return None;
            }
            let result = (map.size >= needed && !map.data.is_null())
                .then(|| read(std::slice::from_raw_parts(map.data, needed)));
            (self.gst.gst_buffer_unmap)(buffer, &mut map);
            result
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        // SAFETY: the reference this frame took over.
        unsafe { (self.gst.gst_mini_object_unref)(self.sample.as_ptr()) }
    }
}
