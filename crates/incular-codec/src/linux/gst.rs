//! The functions of GStreamer that codecs need, loaded with the first one.
//! Nothing links to GStreamer, so applications build without its headers and
//! start on systems without it.

use crate::failure;
use incular_platform::device::DeviceError;
use libloading::os::unix::Library;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_uint, c_ulong, c_void},
    mem::ManuallyDrop,
    ptr::null_mut,
    sync::OnceLock,
};

/// Any `GObject`: an element, a pad, a bus or a factory.
pub(super) type Object = *mut c_void;

pub(super) const STATE_NULL: c_int = 1;
pub(super) const STATE_PLAYING: c_int = 4;
pub(super) const STATE_CHANGE_FAILURE: c_int = 0;
pub(super) const FLOW_OK: c_int = 0;

pub(super) const MESSAGE_ERROR: c_uint = 1 << 1;
pub(super) const BUS_DROP: c_int = 0;

pub(super) const PROBE_BUFFER: c_uint = 1 << 4;
pub(super) const PROBE_QUERY_DOWNSTREAM: c_uint = 1 << 9;
pub(super) const PROBE_OK: c_int = 1;
pub(super) const PROBE_HANDLED: c_int = 4;

/// `GST_QUERY_ALLOCATION`.
pub(super) const QUERY_ALLOCATION: c_uint = 140 << 8 | 1 << 1 | 1 << 2;

/// `GST_BUFFER_FLAG_HEADER`.
pub(super) const BUFFER_HEADER: c_uint = 1 << 10;
/// `GST_BUFFER_FLAG_DELTA_UNIT`: it needs those before it.
pub(super) const BUFFER_DELTA: c_uint = 1 << 13;
/// `GST_CLOCK_TIME_NONE`.
pub(super) const NO_TIME: u64 = u64::MAX;

const MAP_READ: c_uint = 1;
const FORMAT_TIME: c_int = 3;
const MEMORY_READONLY: c_int = 1 << 1;
const FACTORY_DECODER: u64 = 1;
const FACTORY_VIDEO: u64 = 1 << 49;
const FACTORY_AUDIO: u64 = 1 << 50;
/// `GST_RANK_MARGINAL`. What has less is not meant to be chosen.
const RANK_MARGINAL: c_uint = 64;
const PAD_SINK: c_int = 2;

/// `GError`.
#[repr(C)]
pub(super) struct Error {
    domain: u32,
    code: c_int,
    message: *mut c_char,
}

/// `GList`.
#[repr(C)]
pub(super) struct List {
    data: *mut c_void,
    next: *mut List,
    previous: *mut List,
}

/// `GstMiniObject`, the start of messages, queries, samples and buffers.
#[repr(C)]
pub(super) struct MiniObject {
    kind: usize,
    counts: [c_int; 2],
    flags: c_uint,
    functions: [*mut c_void; 3],
    private: c_uint,
    private_pointer: *mut c_void,
}

/// The public start of `GstMessage` and `GstQuery`.
#[repr(C)]
pub(super) struct Kinded {
    object: MiniObject,
    pub(super) kind: c_uint,
}

/// The public start of `GstBuffer`.
#[repr(C)]
pub(super) struct RawBuffer {
    object: MiniObject,
    pool: *mut c_void,
    pub(super) shown: u64,
    decoded: u64,
    pub(super) duration: u64,
}

/// `GstMapInfo`.
#[repr(C)]
pub(super) struct MapInfo {
    memory: *mut c_void,
    flags: c_uint,
    data: *mut u8,
    size: usize,
    max_size: usize,
    user_data: [*mut c_void; 4],
    reserved: [*mut c_void; 4],
}

/// `GstVideoInfo`.
#[repr(C)]
pub(super) struct VideoInfo {
    format: *const c_void,
    interlace_mode: c_int,
    flags: c_int,
    pub(super) width: c_int,
    pub(super) height: c_int,
    size: usize,
    views: c_int,
    chroma_site: c_int,
    pub(super) range: c_int,
    pub(super) matrix: c_int,
    transfer: c_int,
    primaries: c_int,
    ratio: [c_int; 2],
    rate: [c_int; 2],
    offsets: [usize; 4],
    pub(super) strides: [c_int; 4],
    reserved: [*mut c_void; 4],
}

/// `GstVideoFrame`.
#[repr(C)]
pub(super) struct RawFrame {
    pub(super) info: VideoInfo,
    flags: c_int,
    buffer: *mut RawBuffer,
    meta: *mut c_void,
    id: c_int,
    pub(super) data: [*mut u8; 4],
    maps: [MapInfo; 4],
    reserved: [*mut c_void; 4],
}

/// The public start of `GstPadProbeInfo`.
#[repr(C)]
pub(super) struct ProbeInfo {
    kind: c_uint,
    id: c_ulong,
    pub(super) data: *mut c_void,
}

/// `GstAppSinkCallbacks`.
#[repr(C)]
pub(super) struct SinkCallbacks {
    pub(super) ended: Option<unsafe extern "C" fn(Object, *mut c_void)>,
    pub(super) preroll: Option<unsafe extern "C" fn(Object, *mut c_void) -> c_int>,
    pub(super) sample: Option<unsafe extern "C" fn(Object, *mut c_void) -> c_int>,
    pub(super) reserved: [*mut c_void; 4],
}

pub(super) type BusHandler = unsafe extern "C" fn(Object, *mut Kinded, *mut c_void) -> c_int;
pub(super) type Probe = unsafe extern "C" fn(Object, *mut ProbeInfo, *mut c_void) -> c_int;
type Notify = unsafe extern "C" fn(*mut c_void);

macro_rules! functions {
    ($($library:ident = $file:literal { $($name:ident: $type:ty,)* })*) => {
        /// The loaded functions, by their C names.
        pub(super) struct Gst { $($(pub(super) $name: $type,)*)* }

        impl Gst {
            fn open() -> Result<Self, libloading::Error> {
                // SAFETY: opening these libraries runs no code but their own
                // initializers, and each function has the type its header
                // gives it. The libraries are never closed.
                unsafe {
                    $(let $library = ManuallyDrop::new(Library::new($file)?);)*
                    Ok(Self { $($($name: *$library.get::<$type>(stringify!($name).as_bytes())?,)*)* })
                }
            }
        }
    };
}

functions! {
    glib = "libglib-2.0.so.0" {
        g_error_free: unsafe extern "C" fn(*mut Error),
        g_free: unsafe extern "C" fn(*mut c_void),
    }
    gobject = "libgobject-2.0.so.0" {
        g_object_class_find_property: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    }
    gstreamer = "libgstreamer-1.0.so.0" {
        gst_init_check: unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char, *mut *mut Error) -> c_int,
        gst_parse_launch: unsafe extern "C" fn(*const c_char, *mut *mut Error) -> Object,
        gst_util_set_object_arg: unsafe extern "C" fn(Object, *const c_char, *const c_char),
        gst_object_ref_sink: unsafe extern "C" fn(Object) -> Object,
        gst_object_unref: unsafe extern "C" fn(Object),
        gst_object_get_name: unsafe extern "C" fn(Object) -> *mut c_char,
        gst_mini_object_ref: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
        gst_mini_object_unref: unsafe extern "C" fn(*mut c_void),
        gst_element_factory_find: unsafe extern "C" fn(*const c_char) -> Object,
        gst_element_factory_list_get_elements: unsafe extern "C" fn(u64, c_uint) -> *mut List,
        gst_element_factory_list_filter: unsafe extern "C" fn(*mut List, *const c_void, c_int, c_int) -> *mut List,
        gst_plugin_feature_get_rank: unsafe extern "C" fn(Object) -> c_uint,
        gst_plugin_feature_list_free: unsafe extern "C" fn(*mut List),
        gst_bin_get_by_name: unsafe extern "C" fn(Object, *const c_char) -> Object,
        gst_element_set_state: unsafe extern "C" fn(Object, c_int) -> c_int,
        gst_element_get_bus: unsafe extern "C" fn(Object) -> Object,
        gst_element_get_static_pad: unsafe extern "C" fn(Object, *const c_char) -> Object,
        gst_element_send_event: unsafe extern "C" fn(Object, *mut c_void) -> c_int,
        gst_bus_set_sync_handler: unsafe extern "C" fn(Object, Option<BusHandler>, *mut c_void, *const c_void),
        gst_message_parse_error: unsafe extern "C" fn(*mut Kinded, *mut *mut Error, *mut *mut c_char),
        gst_pad_add_probe: unsafe extern "C" fn(Object, c_uint, Probe, *mut c_void, *const c_void) -> c_ulong,
        gst_pad_get_current_caps: unsafe extern "C" fn(Object) -> *mut c_void,
        gst_query_add_allocation_meta: unsafe extern "C" fn(*mut Kinded, usize, *const c_void),
        gst_caps_from_string: unsafe extern "C" fn(*const c_char) -> *mut c_void,
        gst_caps_get_structure: unsafe extern "C" fn(*const c_void, c_uint) -> *mut c_void,
        gst_structure_get_int: unsafe extern "C" fn(*const c_void, *const c_char, *mut c_int) -> c_int,
        gst_structure_get_string: unsafe extern "C" fn(*const c_void, *const c_char) -> *const c_char,
        gst_structure_has_field: unsafe extern "C" fn(*const c_void, *const c_char) -> c_int,
        gst_sample_get_buffer: unsafe extern "C" fn(*mut c_void) -> *mut RawBuffer,
        gst_sample_get_caps: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
        gst_sample_get_segment: unsafe extern "C" fn(*mut c_void) -> *const c_void,
        gst_segment_to_running_time: unsafe extern "C" fn(*const c_void, c_int, u64) -> u64,
        gst_buffer_new_wrapped_full: unsafe extern "C" fn(
            c_int, *const c_void, usize, usize, usize, *mut c_void, Option<Notify>,
        ) -> *mut RawBuffer,
        gst_buffer_map: unsafe extern "C" fn(*mut RawBuffer, *mut MapInfo, c_uint) -> c_int,
        gst_buffer_unmap: unsafe extern "C" fn(*mut RawBuffer, *mut MapInfo),
    }
    app = "libgstapp-1.0.so.0" {
        gst_app_sink_set_callbacks: unsafe extern "C" fn(
            Object, *mut SinkCallbacks, *mut c_void, *const c_void,
        ),
        gst_app_sink_pull_sample: unsafe extern "C" fn(Object) -> *mut c_void,
        gst_app_src_push_buffer: unsafe extern "C" fn(Object, *mut RawBuffer) -> c_int,
        gst_app_src_end_of_stream: unsafe extern "C" fn(Object) -> c_int,
    }
    video = "libgstvideo-1.0.so.0" {
        gst_video_event_new_upstream_force_key_unit: unsafe extern "C" fn(u64, c_int, c_uint) -> *mut c_void,
        gst_video_frame_map: unsafe extern "C" fn(*mut RawFrame, *const VideoInfo, *mut RawBuffer, c_uint) -> c_int,
        gst_video_frame_unmap: unsafe extern "C" fn(*mut RawFrame),
        gst_video_info_from_caps: unsafe extern "C" fn(*mut VideoInfo, *const c_void) -> c_int,
        gst_video_meta_api_get_type: unsafe extern "C" fn() -> usize,
    }
}

/// What a codec works on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Media {
    Video,
    Audio,
}

impl Gst {
    /// Loads GStreamer, without starting it.
    fn load() -> Option<&'static Self> {
        static GST: OnceLock<Option<Gst>> = OnceLock::new();
        GST.get_or_init(|| Self::open().ok()).as_ref()
    }

    pub(super) fn is_installed() -> bool {
        Self::load().is_some()
    }

    /// Loads and starts GStreamer once. The first start on a system looks
    /// through its plugins, which takes a while: not for the UI thread.
    pub(super) fn get() -> Result<&'static Self, DeviceError> {
        static STARTED: OnceLock<Result<(), DeviceError>> = OnceLock::new();
        let gst = Self::load().ok_or(DeviceError::Unsupported)?;
        let started = STARTED.get_or_init(|| {
            let mut error = null_mut();
            // SAFETY: no arguments to parse, and `error` is written on failure.
            let started = unsafe { (gst.gst_init_check)(null_mut(), null_mut(), &raw mut error) };
            if started == 0 {
                return Err(gst.take_error(error));
            }
            Ok(())
        });
        started.clone().map(|()| gst)
    }

    /// Whether the element is installed.
    pub(super) fn has(&self, element: &str) -> bool {
        let Ok(name) = CString::new(element) else {
            return false;
        };
        // SAFETY: the factory is a reference of ours.
        unsafe {
            let factory = (self.gst_element_factory_find)(name.as_ptr());
            if factory.is_null() {
                return false;
            }
            (self.gst_object_unref)(factory);
        }
        true
    }

    /// The installed decoders of `caps`, the best first. The system ranks
    /// those that use hardware above the others.
    pub(super) fn decoders(&self, media: Media, caps: &str) -> Vec<String> {
        let Ok(caps) = CString::new(caps) else {
            return Vec::new();
        };
        let kind = FACTORY_DECODER
            | match media {
                Media::Video => FACTORY_VIDEO,
                Media::Audio => FACTORY_AUDIO,
            };
        let mut found = Vec::new();
        // SAFETY: both lists and the caps are ours and freed once. The nodes
        // hold factories, whose names are copied and freed.
        unsafe {
            let caps = (self.gst_caps_from_string)(caps.as_ptr());
            if caps.is_null() {
                return Vec::new();
            }
            let all = (self.gst_element_factory_list_get_elements)(kind, RANK_MARGINAL);
            let fitting = (self.gst_element_factory_list_filter)(all, caps, PAD_SINK, 0);
            let mut node = fitting;
            while !node.is_null() {
                let factory = (*node).data;
                let name = (self.gst_object_get_name)(factory);
                if !name.is_null() {
                    let rank = (self.gst_plugin_feature_get_rank)(factory);
                    let text = CStr::from_ptr(name).to_string_lossy().into_owned();
                    found.push((std::cmp::Reverse(rank), text));
                    (self.g_free)(name.cast());
                }
                node = (*node).next;
            }
            (self.gst_plugin_feature_list_free)(fitting);
            (self.gst_plugin_feature_list_free)(all);
            (self.gst_mini_object_unref)(caps);
        }
        found.sort_unstable();
        found.into_iter().map(|(_, name)| name).collect()
    }

    pub(super) fn take_error(&self, error: *mut Error) -> DeviceError {
        if error.is_null() {
            return failure("GStreamer gave no reason");
        }
        // SAFETY: a `GError` handed to us, freed once.
        unsafe {
            let read = DeviceError::Platform {
                code: (*error).code.into(),
                message: CStr::from_ptr((*error).message)
                    .to_string_lossy()
                    .into_owned(),
            };
            (self.g_error_free)(error);
            read
        }
    }

    /// Sets a property from its text, as `gst-launch` does, if the object has
    /// it: they come and go with the versions of the plugins.
    pub(super) fn set(&self, object: Object, name: &CStr, value: &str) {
        let Ok(value) = CString::new(value) else {
            return;
        };
        // SAFETY: every `GObject` starts with a pointer to its class. Values
        // that do not fit only log.
        unsafe {
            let class = *object.cast::<*mut c_void>();
            if !(self.g_object_class_find_property)(class, name.as_ptr()).is_null() {
                (self.gst_util_set_object_arg)(object, name.as_ptr(), value.as_ptr());
            }
        }
    }
}

/// A reference to a buffer that goes into a pipeline.
pub(super) struct Buffer {
    gst: &'static Gst,
    raw: *mut RawBuffer,
}

impl Buffer {
    /// Lends `memory` to GStreamer, which drops it on any of its threads when
    /// the last element is done with it.
    pub(super) fn new<T: AsRef<[u8]> + Send + Sync + 'static>(
        gst: &'static Gst,
        memory: T,
        time: u64,
        is_key: bool,
    ) -> Self {
        unsafe extern "C" fn free<T>(memory: *mut c_void) {
            // SAFETY: the box from below, given back once.
            drop(unsafe { Box::from_raw(memory.cast::<T>()) });
        }
        let memory = Box::into_raw(Box::new(memory));
        // SAFETY: the bytes stay where they are until `free`, since the box is
        // not touched, and nobody writes to read-only memory. The new buffer
        // is not shared yet.
        unsafe {
            let bytes = (*memory).as_ref();
            let raw = (gst.gst_buffer_new_wrapped_full)(
                MEMORY_READONLY,
                bytes.as_ptr().cast(),
                bytes.len(),
                0,
                bytes.len(),
                memory.cast(),
                Some(free::<T>),
            );
            (*raw).shown = time;
            if !is_key {
                (*raw).object.flags |= BUFFER_DELTA;
            }
            Self { gst, raw }
        }
    }

    pub(super) fn set_duration(&mut self, duration: u64) {
        // SAFETY: called before the buffer is shared.
        unsafe { (*self.raw).duration = duration };
    }

    pub(super) fn time(&self) -> u64 {
        // SAFETY: a live buffer.
        unsafe { (*self.raw).shown }
    }

    /// Hands the reference to a function that takes it.
    pub(super) fn into_raw(self) -> *mut RawBuffer {
        ManuallyDrop::new(self).raw
    }
}

impl Clone for Buffer {
    fn clone(&self) -> Self {
        // SAFETY: a live buffer.
        unsafe { (self.gst.gst_mini_object_ref)(self.raw.cast()) };
        Self {
            gst: self.gst,
            raw: self.raw,
        }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: the reference is ours.
        unsafe { (self.gst.gst_mini_object_unref)(self.raw.cast()) }
    }
}

/// What a pipeline puts out: a buffer and what is known of it.
pub(super) struct Sample {
    pub(super) gst: &'static Gst,
    raw: *mut c_void,
}

impl Sample {
    /// # Safety
    ///
    /// `raw` is null or a reference to a sample that nobody else drops.
    pub(super) unsafe fn new(gst: &'static Gst, raw: *mut c_void) -> Option<Self> {
        let sample = (!raw.is_null()).then_some(Self { gst, raw })?;
        // From here on, `drop` frees it.
        (!sample.buffer().is_null() && !sample.caps().is_null()).then_some(sample)
    }

    pub(super) fn buffer(&self) -> *mut RawBuffer {
        // SAFETY: a live sample, which keeps its buffer.
        unsafe { (self.gst.gst_sample_get_buffer)(self.raw) }
    }

    fn caps(&self) -> *mut c_void {
        // SAFETY: a live sample, which keeps its caps.
        unsafe { (self.gst.gst_sample_get_caps)(self.raw) }
    }

    pub(super) fn has_flag(&self, flag: c_uint) -> bool {
        // SAFETY: the buffer is alive as long as the sample.
        unsafe { (*self.buffer()).object.flags & flag != 0 }
    }

    /// The time on the clock of the inputs. Some encoders move their own.
    pub(super) fn time(&self) -> Option<std::time::Duration> {
        // SAFETY: the buffer and the segment are alive as long as the sample.
        let time = unsafe {
            let segment = (self.gst.gst_sample_get_segment)(self.raw);
            let shown = (*self.buffer()).shown;
            if segment.is_null() || shown == NO_TIME {
                return None;
            }
            (self.gst.gst_segment_to_running_time)(segment, FORMAT_TIME, shown)
        };
        (time != NO_TIME).then(|| std::time::Duration::from_nanos(time))
    }

    /// A number from the caps.
    pub(super) fn number(&self, field: &CStr) -> Option<u32> {
        let mut number = 0;
        // SAFETY: the caps are alive as long as the sample, and never empty.
        let is_there = unsafe {
            let fields = (self.gst.gst_caps_get_structure)(self.caps(), 0);
            (self.gst.gst_structure_get_int)(fields, field.as_ptr(), &raw mut number)
        };
        (is_there != 0).then(|| u32::try_from(number).ok())?
    }

    /// Hands a text of the caps to `read`.
    pub(super) fn text<T>(&self, field: &CStr, read: impl FnOnce(&str) -> Option<T>) -> Option<T> {
        // SAFETY: as above. The text lives in the caps.
        unsafe {
            let fields = (self.gst.gst_caps_get_structure)(self.caps(), 0);
            let text = (self.gst.gst_structure_get_string)(fields, field.as_ptr());
            if text.is_null() {
                return None;
            }
            read(CStr::from_ptr(text).to_str().ok()?)
        }
    }

    /// Lends the bytes.
    pub(super) fn read<T>(&self, read: impl FnOnce(&[u8]) -> T) -> Option<T> {
        // SAFETY: the slice ends before the buffer is unmapped, and `MapInfo`
        // is plain data that the call fills.
        unsafe {
            let buffer = self.buffer();
            let mut map: MapInfo = std::mem::zeroed();
            if (self.gst.gst_buffer_map)(buffer, &raw mut map, MAP_READ) == 0 {
                return None;
            }
            let bytes = if map.size == 0 {
                &[]
            } else {
                std::slice::from_raw_parts(map.data, map.size)
            };
            let result = read(bytes);
            (self.gst.gst_buffer_unmap)(buffer, &raw mut map);
            Some(result)
        }
    }

    /// Maps the planes of a raw picture, each where it lies.
    pub(super) fn map_picture(&self) -> Option<MappedPicture> {
        // SAFETY: both structures are plain data that the calls fill. The
        // mapping keeps a reference to the buffer.
        unsafe {
            let mut info: VideoInfo = std::mem::zeroed();
            if (self.gst.gst_video_info_from_caps)(&raw mut info, self.caps()) == 0 {
                return None;
            }
            let mut frame: RawFrame = std::mem::zeroed();
            let mapped = (self.gst.gst_video_frame_map)(
                &raw mut frame,
                &raw const info,
                self.buffer(),
                MAP_READ,
            );
            (mapped != 0).then_some(MappedPicture {
                gst: self.gst,
                frame,
            })
        }
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        // SAFETY: the reference is ours.
        unsafe { (self.gst.gst_mini_object_unref)(self.raw) }
    }
}

/// A picture that the CPU can read until this is dropped.
pub(super) struct MappedPicture {
    gst: &'static Gst,
    pub(super) frame: RawFrame,
}

// SAFETY: buffers are counted atomically and may be unmapped on any thread, and
// this one is only read.
unsafe impl Send for MappedPicture {}
// SAFETY: as above.
unsafe impl Sync for MappedPicture {}

impl Drop for MappedPicture {
    fn drop(&mut self) {
        // SAFETY: mapped by `Sample::map_picture`.
        unsafe { (self.gst.gst_video_frame_unmap)(&raw mut self.frame) }
    }
}

/// Whether the stream that reaches `pad` says something about `field`.
///
/// # Safety
///
/// `pad` is a live pad.
pub(super) unsafe fn pad_has(gst: &Gst, pad: Object, field: &CStr) -> bool {
    // SAFETY: guaranteed by the caller. The caps are a reference of ours.
    unsafe {
        let caps = (gst.gst_pad_get_current_caps)(pad);
        if caps.is_null() {
            return false;
        }
        let fields = (gst.gst_caps_get_structure)(caps, 0);
        let has = (gst.gst_structure_has_field)(fields, field.as_ptr()) != 0;
        (gst.gst_mini_object_unref)(caps);
        has
    }
}

/// Does nothing if there is no object.
///
/// # Safety
///
/// `object` is null or a reference that nobody else drops.
pub(super) unsafe fn release(gst: &Gst, object: Object) {
    if !object.is_null() {
        // SAFETY: guaranteed by the caller.
        unsafe { (gst.gst_object_unref)(object) }
    }
}
