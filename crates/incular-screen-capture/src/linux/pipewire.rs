//! Frames of a PipeWire stream. The library is loaded when it is first used,
//! so an app needs neither its headers to build nor the library to start.
//!
//! The compositor shares a few buffers with this process and fills them in
//! turn. A frame borrows one: the buffer goes back to the compositor when the
//! last clone of the frame is dropped, on whatever thread that is.

use super::{
    memory::Mapping,
    pod::{self, Choice, MANDATORY, Value},
};
use crate::{CaptureOptions, output::Output, pacer::Pacer};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_video::{
    DmaBuf, DmaBufPlane, FramePlanes, PixelPlane, RgbLayout, Rotation, VideoFrame,
};
use libloading::os::unix::Library;
use std::{
    cell::{RefCell, UnsafeCell},
    ffi::{CStr, c_char, c_int, c_void},
    os::fd::{BorrowedFd, IntoRawFd as _, OwnedFd},
    ptr::{null, null_mut},
    sync::{Arc, OnceLock},
    thread,
    time::{Duration, Instant},
};

/// An object of the library. Its insides are not looked at.
type Object = *mut c_void;

/// `struct pw_buffer`, as far as it is used.
#[repr(C)]
struct Buffer {
    buffer: *const SpaBuffer,
}

/// `struct spa_buffer`.
#[repr(C)]
struct SpaBuffer {
    meta_count: u32,
    data_count: u32,
    metas: *const Meta,
    datas: *const Data,
}

/// `struct spa_meta`.
#[repr(C)]
struct Meta {
    kind: u32,
    size: u32,
    data: *const c_void,
}

/// `struct spa_data`.
#[repr(C)]
struct Data {
    kind: u32,
    flags: u32,
    fd: i64,
    map_offset: u32,
    max_size: u32,
    data: *mut c_void,
    chunk: *const Chunk,
}

/// `struct spa_chunk`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Chunk {
    offset: u32,
    size: u32,
    stride: i32,
    flags: i32,
}

/// `struct spa_meta_header`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Header {
    flags: u32,
    offset: u32,
    time: i64,
    decode_offset: i64,
    sequence: u64,
}

/// `struct spa_meta_region`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Region {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

/// `struct spa_hook`, which the library fills.
#[repr(C)]
struct Hook([*mut c_void; 6]);

/// `struct pw_stream_events`, version 0.
#[repr(C)]
struct Events {
    version: u32,
    destroy: Option<unsafe extern "C" fn(*mut c_void)>,
    state_changed: Option<unsafe extern "C" fn(*mut c_void, c_int, c_int, *const c_char)>,
    control_info: Option<unsafe extern "C" fn(*mut c_void, u32, *const c_void)>,
    io_changed: Option<unsafe extern "C" fn(*mut c_void, u32, *mut c_void, u32)>,
    param_changed: Option<unsafe extern "C" fn(*mut c_void, u32, *const u32)>,
    add_buffer: Option<unsafe extern "C" fn(*mut c_void, *mut Buffer)>,
    remove_buffer: Option<unsafe extern "C" fn(*mut c_void, *mut Buffer)>,
    process: Option<unsafe extern "C" fn(*mut c_void)>,
    drained: Option<unsafe extern "C" fn(*mut c_void)>,
}

macro_rules! functions {
    ($($name:ident: $type:ty,)*) => {
        /// The loaded functions, by their C names.
        struct PipeWire { $($name: $type,)* }

        impl PipeWire {
            fn open() -> Result<Self, libloading::Error> {
                // SAFETY: opening the library runs no code but its own
                // initializers, and each function has the type its header
                // gives it. The library is never closed.
                unsafe {
                    let library = std::mem::ManuallyDrop::new(Library::new("libpipewire-0.3.so.0")?);
                    Ok(Self { $($name: *library.get::<$type>(stringify!($name).as_bytes())?,)* })
                }
            }
        }
    };
}

functions! {
    pw_init: unsafe extern "C" fn(*mut c_int, *mut c_void),
    pw_thread_loop_new: unsafe extern "C" fn(*const c_char, *const c_void) -> Object,
    pw_thread_loop_destroy: unsafe extern "C" fn(Object),
    pw_thread_loop_get_loop: unsafe extern "C" fn(Object) -> Object,
    pw_thread_loop_start: unsafe extern "C" fn(Object) -> c_int,
    pw_thread_loop_stop: unsafe extern "C" fn(Object),
    pw_thread_loop_lock: unsafe extern "C" fn(Object),
    pw_thread_loop_unlock: unsafe extern "C" fn(Object),
    pw_context_new: unsafe extern "C" fn(Object, Object, usize) -> Object,
    pw_context_destroy: unsafe extern "C" fn(Object),
    pw_context_connect_fd: unsafe extern "C" fn(Object, c_int, Object, usize) -> Object,
    pw_core_disconnect: unsafe extern "C" fn(Object) -> c_int,
    pw_properties_new: unsafe extern "C" fn(*const c_char, ...) -> Object,
    pw_stream_new: unsafe extern "C" fn(Object, *const c_char, Object) -> Object,
    pw_stream_destroy: unsafe extern "C" fn(Object),
    pw_stream_add_listener: unsafe extern "C" fn(Object, *mut Hook, *const Events, *mut c_void),
    pw_stream_connect: unsafe extern "C" fn(
        Object, c_int, u32, c_int, *const *const u64, u32,
    ) -> c_int,
    pw_stream_update_params: unsafe extern "C" fn(Object, *const *const u64, u32) -> c_int,
    pw_stream_dequeue_buffer: unsafe extern "C" fn(Object) -> *mut Buffer,
    pw_stream_queue_buffer: unsafe extern "C" fn(Object, *mut Buffer) -> c_int,
}

fn library() -> Option<&'static PipeWire> {
    static LIBRARY: OnceLock<Option<PipeWire>> = OnceLock::new();
    LIBRARY
        .get_or_init(|| match PipeWire::open() {
            Ok(library) => {
                // SAFETY: it may be called without arguments, and is called
                // once before all else.
                unsafe { (library.pw_init)(null_mut(), null_mut()) };
                Some(library)
            }
            Err(error) => {
                tracing::debug!("PipeWire is not installed: {error}");
                None
            }
        })
        .as_ref()
}

pub(super) fn is_installed() -> bool {
    library().is_some()
}

/// The library's thread, whose lock guards everything it made.
struct Loop {
    library: &'static PipeWire,
    raw: Object,
}

/// Held as long as the lock is. A thread may take it more than once.
struct Locked<'a>(&'a Loop);

impl Loop {
    fn lock(&self) -> Locked<'_> {
        // SAFETY: a live loop. This works even after its thread has ended.
        unsafe { (self.library.pw_thread_loop_lock)(self.raw) };
        Locked(self)
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        // SAFETY: this thread took the lock.
        unsafe { (self.0.library.pw_thread_loop_unlock)(self.0.raw) };
    }
}

impl Drop for Loop {
    fn drop(&mut self) {
        // SAFETY: its thread was stopped, and nothing else uses it any more.
        unsafe { (self.library.pw_thread_loop_destroy)(self.raw) };
    }
}

/// What the callbacks, the frames and the app's handle share.
struct Shared {
    /// Only for whoever holds the lock of the loop, as the callbacks do.
    state: RefCell<State>,
    looped: Loop,
    output: Output,
    /// Not every compositor keeps to the frame rate that was settled.
    pacer: Pacer,
    started: Instant,
}

// SAFETY: the pointers lead to objects of the library that any thread may use
// under the lock of the loop, which guards the `RefCell` as well.
unsafe impl Send for Shared {}
// SAFETY: as above.
unsafe impl Sync for Shared {}

struct State {
    /// Null once it is destroyed.
    stream: Object,
    format: Option<Format>,
    buffers: Vec<Known>,
    next_id: u64,
}

#[derive(Clone, Copy)]
struct Format {
    size: PhysicalSize,
    layout: RgbLayout,
    /// The name that DRM has for it.
    drm: u32,
}

/// A buffer that the compositor shares with this process.
struct Known {
    /// Never used again, unlike the address.
    id: u64,
    raw: *mut Buffer,
    memory: Memory,
}

enum Memory {
    /// Mapped here and not by the library, which would unmap it while a frame
    /// still shows it.
    Shared(Arc<Mapping>),
    Gpu {
        fd: OwnedFd,
        /// The same for each frame, so that the renderer opens it once.
        opened: Option<Arc<DmaBuf>>,
    },
    Unknown,
}

/// A buffer that a frame uses. It goes back when this is dropped.
struct Loan {
    shared: Arc<Shared>,
    id: u64,
}

impl Drop for Loan {
    fn drop(&mut self) {
        let _locked = self.shared.looped.lock();
        let (stream, buffer) = {
            let state = self.shared.state.borrow();
            let known = state.buffers.iter().find(|known| known.id == self.id);
            // The stream may have ended, or changed its buffers.
            let Some(known) = known.filter(|_| !state.stream.is_null()) else {
                return;
            };
            (state.stream, known.raw)
        };
        // SAFETY: both are alive, and the buffer was taken from the stream.
        unsafe { (self.shared.looped.library.pw_stream_queue_buffer)(stream, buffer) };
    }
}

/// The pixels of a frame in shared memory.
struct Pixels {
    memory: Arc<Mapping>,
    offset: usize,
    stride: u32,
    _loan: Loan,
}

impl FramePlanes for Pixels {
    fn plane(&self, _index: usize) -> PixelPlane<'_> {
        PixelPlane {
            data: self.memory.bytes().get(self.offset..).unwrap_or_default(),
            stride: self.stride,
        }
    }
}

/// `enum spa_param_type`.
mod param {
    pub(super) const ENUM_FORMAT: u32 = 3;
    pub(super) const FORMAT: u32 = 4;
    pub(super) const BUFFERS: u32 = 5;
    pub(super) const META: u32 = 6;
}

/// `enum spa_type`, the objects.
mod object {
    pub(super) const FORMAT: u32 = 0x40003;
    pub(super) const BUFFERS: u32 = 0x40004;
    pub(super) const META: u32 = 0x40005;
}

/// `enum spa_format`.
mod format {
    pub(super) const MEDIA_TYPE: u32 = 1;
    pub(super) const MEDIA_SUBTYPE: u32 = 2;
    pub(super) const FORMAT: u32 = 0x20001;
    pub(super) const MODIFIER: u32 = 0x20002;
    pub(super) const SIZE: u32 = 0x20003;
    pub(super) const FRAME_RATE: u32 = 0x20004;
    pub(super) const MOST_FRAME_RATE: u32 = 0x20005;
}

/// `enum spa_param_buffers`.
mod buffers {
    pub(super) const COUNT: u32 = 1;
    pub(super) const BLOCKS: u32 = 2;
    pub(super) const DATA_TYPE: u32 = 6;
}

/// `enum spa_meta_type`.
mod meta {
    pub(super) const HEADER: u32 = 1;
    pub(super) const CROP: u32 = 2;
    pub(super) const TRANSFORM: u32 = 8;
}

/// `enum spa_data_type`.
const MEM_FD: u32 = 2;
const DMA_BUF: u32 = 3;

/// Pixels in rows, from the top: the one layout that every GPU and the CPU can
/// read.
const LINEAR: u64 = 0;

/// `enum spa_video_format`, with how the renderer and DRM call them.
const FORMATS: [(u32, RgbLayout, &[u8; 4]); 4] = [
    (8, RgbLayout::Bgra, b"XR24"),
    (7, RgbLayout::Rgba, b"XB24"),
    (12, RgbLayout::Bgra, b"AR24"),
    (11, RgbLayout::Rgba, b"AB24"),
];

/// What this end of the stream can take.
fn offer(is_on_gpu: bool, frame_rate: Option<u32>) -> Vec<u64> {
    let names = FORMATS.map(|(name, ..)| Value::Id(name));
    // The first is the default, and comes again as one of the choices.
    let names: Vec<_> = names.iter().take(1).chain(&names).copied().collect();
    let mut offer = pod::Object::new(object::FORMAT, param::ENUM_FORMAT)
        // Raw video.
        .with(format::MEDIA_TYPE, Value::Id(2))
        .with(format::MEDIA_SUBTYPE, Value::Id(1))
        .choice(format::FORMAT, Choice::Enum, &names);
    if is_on_gpu {
        offer = offer.with_flags(
            format::MODIFIER,
            MANDATORY,
            Value::Long(LINEAR.cast_signed()),
        );
    }
    offer = offer
        .choice(
            format::SIZE,
            Choice::Range,
            &[
                Value::Rectangle(1920, 1080),
                Value::Rectangle(1, 1),
                Value::Rectangle(16384, 16384),
            ],
        )
        // 0 is what compositors say, because they send frames as they come.
        .choice(
            format::FRAME_RATE,
            Choice::Range,
            &[
                Value::Fraction(0, 1),
                Value::Fraction(0, 1),
                Value::Fraction(1000, 1),
            ],
        );
    if let Some(rate) = frame_rate {
        offer = offer.choice(
            format::MOST_FRAME_RATE,
            Choice::Range,
            &[
                Value::Fraction(rate, 1),
                Value::Fraction(1, 1),
                Value::Fraction(rate, 1),
            ],
        );
    }
    offer.finish()
}

fn pointers(objects: &[Vec<u64>]) -> Vec<*const u64> {
    objects.iter().map(|object| object.as_ptr()).collect()
}

/// A running stream. Dropping it ends the stream.
pub(super) struct Stream(Option<Parts>);

struct Parts {
    context: Object,
    core: Object,
    /// Boxed, because the library links to it.
    hook: Box<UnsafeCell<Hook>>,
    shared: Arc<Shared>,
}

// SAFETY: as `Shared`.
unsafe impl Send for Parts {}
// SAFETY: `&self` offers nothing.
unsafe impl Sync for Parts {}

static EVENTS: Events = Events {
    version: 0,
    destroy: None,
    state_changed: Some(state_changed),
    control_info: None,
    io_changed: None,
    param_changed: Some(param_changed),
    add_buffer: Some(add_buffer),
    remove_buffer: Some(remove_buffer),
    process: Some(process),
    drained: None,
};

impl Stream {
    /// Reads the node `source` of the PipeWire that `remote` leads to.
    pub(super) fn start(
        remote: OwnedFd,
        source: u32,
        options: &CaptureOptions,
        output: Output,
    ) -> Result<Self, DeviceError> {
        let library = library().ok_or(DeviceError::Unsupported)?;
        // SAFETY: the calls are made in the order that the library wants, with
        // live objects and terminated texts, and the lock is held once its
        // thread runs. It takes the descriptor and the properties.
        unsafe {
            let raw = (library.pw_thread_loop_new)(c"incular-screen".as_ptr(), null());
            if raw.is_null() {
                return Err(DeviceError::Unavailable);
            }
            let mut this = Self(Some(Parts {
                context: null_mut(),
                core: null_mut(),
                hook: Box::new(UnsafeCell::new(Hook([null_mut(); 6]))),
                shared: Arc::new(Shared {
                    state: RefCell::new(State {
                        stream: null_mut(),
                        format: None,
                        buffers: Vec::new(),
                        next_id: 0,
                    }),
                    looped: Loop { library, raw },
                    pacer: Pacer::new(output.clone(), options.interval()),
                    output,
                    started: Instant::now(),
                }),
            }));
            let parts = this.0.as_mut().expect("just made");
            let shared = parts.shared.clone();
            // What fails from here on is cleaned up by the drop of `this`.
            let check = |object: Object| {
                if object.is_null() {
                    Err(DeviceError::Unavailable)
                } else {
                    Ok(object)
                }
            };
            if (library.pw_thread_loop_start)(raw) < 0 {
                return Err(DeviceError::Unavailable);
            }
            let _locked = shared.looped.lock();
            let looped = (library.pw_thread_loop_get_loop)(raw);
            parts.context = check((library.pw_context_new)(looped, null_mut(), 0))?;
            parts.core = check((library.pw_context_connect_fd)(
                parts.context,
                remote.into_raw_fd(),
                null_mut(),
                0,
            ))?;
            let properties = (library.pw_properties_new)(
                c"media.type".as_ptr(),
                c"Video".as_ptr(),
                c"media.category".as_ptr(),
                c"Capture".as_ptr(),
                c"media.role".as_ptr(),
                c"Screen".as_ptr(),
                null::<c_char>(),
            );
            let stream = check((library.pw_stream_new)(
                parts.core,
                c"Screen capture".as_ptr(),
                properties,
            ))?;
            shared.state.borrow_mut().stream = stream;
            (library.pw_stream_add_listener)(
                stream,
                parts.hook.get(),
                &raw const EVENTS,
                Arc::as_ptr(&shared).cast_mut().cast(),
            );
            let rate = Some(options.frame_rate);
            // The compositor takes the first that it can do.
            let offers = [
                offer(true, rate),
                offer(false, rate),
                offer(true, None),
                offer(false, None),
            ];
            const INPUT: c_int = 0;
            const AUTOCONNECT: c_int = 1 << 0;
            const DONT_RECONNECT: c_int = 1 << 7;
            let connected = (library.pw_stream_connect)(
                stream,
                INPUT,
                source,
                AUTOCONNECT | DONT_RECONNECT,
                pointers(&offers).as_ptr(),
                offers.len() as u32,
            );
            if connected < 0 {
                return Err(DeviceError::Platform {
                    code: connected.into(),
                    message: "PipeWire refused the stream".into(),
                });
            }
            Ok(this)
        }
    }
}

impl Parts {
    fn end(&self) {
        let looped = &self.shared.looped;
        let library = looped.library;
        // SAFETY: the thread ends first, so no callback runs any more. The
        // lock keeps frames from giving buffers back meanwhile, and they find
        // no stream afterwards.
        unsafe {
            (library.pw_thread_loop_stop)(looped.raw);
            let _locked = looped.lock();
            let stream = std::mem::replace(&mut self.shared.state.borrow_mut().stream, null_mut());
            if !stream.is_null() {
                (library.pw_stream_destroy)(stream);
            }
            if !self.core.is_null() {
                (library.pw_core_disconnect)(self.core);
            }
            if !self.context.is_null() {
                (library.pw_context_destroy)(self.context);
            }
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let Some(parts) = self.0.take() else {
            return;
        };
        // Not here: it waits for the library's thread, which may be this one,
        // or wait for something that this one holds.
        let ended = thread::Builder::new()
            .name("incular-screen-end".into())
            .spawn(move || parts.end());
        if let Err(error) = ended {
            tracing::warn!("cannot end the screen capture in order: {error}");
        }
    }
}

/// # Safety
///
/// `data` is the pointer that [`Stream::start`] gave the library, in one of its
/// callbacks.
unsafe fn shared(data: *mut c_void) -> Arc<Shared> {
    let data: *const Shared = data.cast_const().cast();
    // SAFETY: it came from an `Arc` that lives until the callbacks have ended.
    // A callback may drop the app's last handle, so it holds one of its own.
    unsafe {
        Arc::increment_strong_count(data);
        Arc::from_raw(data)
    }
}

unsafe extern "C" fn state_changed(
    data: *mut c_void,
    old: c_int,
    new: c_int,
    error: *const c_char,
) {
    const ERROR: c_int = -1;
    const UNCONNECTED: c_int = 0;
    // SAFETY: called back with the pointer that was given, and with a text or
    // null.
    let (shared, message) = unsafe {
        let message = (!error.is_null()).then(|| CStr::from_ptr(error));
        let message = message.map_or_else(String::new, |text| text.to_string_lossy().into_owned());
        (shared(data), message)
    };
    tracing::debug!("PipeWire stream state {old} -> {new} {message}");
    match new {
        // The window was closed, or the display unplugged. The portal says so
        // too, but maybe later.
        ERROR if message == "target not found" || message == "no target node available" => {
            shared.output.close();
        }
        ERROR => shared
            .output
            .fail(DeviceError::Platform { code: 0, message }),
        UNCONNECTED if old != ERROR => shared.output.close(),
        _ => {}
    }
}

fn chosen(param: &[u8]) -> Option<Format> {
    let Value::Id(name) = pod::property(param, format::FORMAT)? else {
        return None;
    };
    let Value::Rectangle(width, height) = pod::property(param, format::SIZE)? else {
        return None;
    };
    let (_, layout, drm) = FORMATS.into_iter().find(|(known, ..)| *known == name)?;
    Some(Format {
        size: PhysicalSize::new(width, height),
        layout,
        drm: u32::from_le_bytes(*drm),
    })
}

/// The format was settled, for the first time or because the size changed.
unsafe extern "C" fn param_changed(data: *mut c_void, id: u32, param: *const u32) {
    if id != param::FORMAT {
        return;
    }
    // SAFETY: called back with the pointer that was given, and with a value
    // that lives through this call, or null.
    let (shared, param) = unsafe { (shared(data), pod::bytes(param)) };
    // Null: the stream pauses, and may go on in another format.
    let Some(param) = param else {
        return;
    };
    let Some(format) = chosen(param) else {
        shared.output.fail(DeviceError::Unsupported);
        return;
    };
    let is_on_gpu = pod::property(param, format::MODIFIER).is_some();
    let stream = {
        let mut state = shared.state.borrow_mut();
        state.format = Some(format);
        state.stream
    };
    let kind = if is_on_gpu { DMA_BUF } else { MEM_FD };
    let extra = |kind: u32, size: usize| {
        pod::Object::new(object::META, param::META)
            .with(1, Value::Id(kind))
            .with(2, Value::Int(size as i32))
            .finish()
    };
    // Enough for one on the screen, one that waits for it, those that the GPU
    // still reads and one that the app keeps.
    let params = [
        pod::Object::new(object::BUFFERS, param::BUFFERS)
            .choice(
                buffers::COUNT,
                Choice::Range,
                &[Value::Int(8), Value::Int(3), Value::Int(16)],
            )
            .with(buffers::BLOCKS, Value::Int(1))
            .choice(buffers::DATA_TYPE, Choice::Flags, &[Value::Int(1 << kind)])
            .finish(),
        extra(meta::HEADER, size_of::<Header>()),
        extra(meta::CROP, size_of::<Region>()),
        extra(meta::TRANSFORM, size_of::<u32>()),
    ];
    // SAFETY: a live stream, in its own thread, and values that it copies.
    unsafe {
        (shared.looped.library.pw_stream_update_params)(
            stream,
            pointers(&params).as_ptr(),
            params.len() as u32,
        );
    }
}

unsafe extern "C" fn add_buffer(data: *mut c_void, raw: *mut Buffer) {
    // SAFETY: called back with the pointer that was given, and with a buffer
    // that lives until `remove_buffer`.
    let (shared, first) = unsafe {
        let buffer = &*(*raw).buffer;
        let first = (buffer.data_count > 0).then(|| &*buffer.datas);
        (shared(data), first)
    };
    let memory = first.map(|data| {
        // Without memory of its own if the compositor could make none.
        let fd = c_int::try_from(data.fd).ok().filter(|fd| *fd >= 0);
        let Some(fd) = fd else {
            return Ok(Memory::Unknown);
        };
        // SAFETY: a descriptor that the buffer keeps open.
        let fd = unsafe { BorrowedFd::borrow_raw(fd) };
        match data.kind {
            MEM_FD => Mapping::new(fd, data.map_offset as usize, data.max_size as usize, false)
                .map(|mapping| Memory::Shared(Arc::new(mapping))),
            DMA_BUF => fd
                .try_clone_to_owned()
                .map(|fd| Memory::Gpu { fd, opened: None }),
            _ => Ok(Memory::Unknown),
        }
    });
    let memory = match memory {
        Some(Ok(memory)) => memory,
        Some(Err(error)) => {
            tracing::warn!("cannot open a buffer of the screen capture: {error}");
            Memory::Unknown
        }
        None => Memory::Unknown,
    };
    if let (Memory::Unknown, Some(data)) = (&memory, first) {
        tracing::debug!("a buffer of kind {} has no memory", data.kind);
    }
    let mut state = shared.state.borrow_mut();
    let id = state.next_id;
    state.next_id += 1;
    state.buffers.push(Known { id, raw, memory });
}

unsafe extern "C" fn remove_buffer(data: *mut c_void, raw: *mut Buffer) {
    // SAFETY: called back with the pointer that was given.
    let shared = unsafe { shared(data) };
    // Frames that still show it have the memory, but nothing to give back.
    let mut state = shared.state.borrow_mut();
    state.buffers.retain(|known| known.raw != raw);
}

/// A frame has arrived.
unsafe extern "C" fn process(data: *mut c_void) {
    // SAFETY: called back with the pointer that was given.
    let shared = unsafe { shared(data) };
    let library = shared.looped.library;
    let stream = shared.state.borrow().stream;
    let mut newest: *mut Buffer = null_mut();
    loop {
        // SAFETY: a live stream, in its own thread.
        let next = unsafe { (library.pw_stream_dequeue_buffer)(stream) };
        if next.is_null() {
            break;
        }
        if !newest.is_null() {
            // SAFETY: as above, with a buffer that was just taken.
            unsafe { (library.pw_stream_queue_buffer)(stream, newest) };
        }
        newest = next;
    }
    if newest.is_null() {
        return;
    }
    let found = {
        let state = shared.state.borrow();
        let known = state.buffers.iter().find(|known| known.raw == newest);
        known.map(|known| known.id)
    };
    let Some(id) = found else {
        return;
    };
    // From here on its drop gives the buffer back.
    let loan = Loan {
        shared: shared.clone(),
        id,
    };
    // SAFETY: the buffer is this end's until it is queued again, and has the
    // shape that its header gives it.
    let buffer = unsafe { &*(*newest).buffer };
    let format = shared.state.borrow().format;
    if let Some(format) = format
        && let Some(frame) = frame(&shared, buffer, format, loan)
    {
        shared.pacer.show(frame);
    }
}

/// What the compositor says of a frame beside its pixels.
///
/// # Safety
///
/// `T` is what a value of this kind holds.
unsafe fn extra<T: Copy>(buffer: &SpaBuffer, kind: u32) -> Option<T> {
    if buffer.meta_count == 0 {
        return None;
    }
    // SAFETY: the buffer has that many, and each has as many bytes as it says.
    unsafe {
        let metas = std::slice::from_raw_parts(buffer.metas, buffer.meta_count as usize);
        let found = metas.iter().find(|meta| meta.kind == kind)?;
        let is_whole = !found.data.is_null() && found.size as usize >= size_of::<T>();
        is_whole.then(|| found.data.cast::<T>().read_unaligned())
    }
}

/// `None` if the buffer has no new picture.
fn frame(
    shared: &Arc<Shared>,
    buffer: &SpaBuffer,
    format: Format,
    loan: Loan,
) -> Option<VideoFrame> {
    const CORRUPTED: i32 = 1 << 0;
    const HEADER_CORRUPTED: u32 = 1 << 1;
    if buffer.data_count == 0 {
        return None;
    }
    // SAFETY: the buffer has at least one, with a description of what is in it.
    let (max_size, chunk) = unsafe {
        let data = &*buffer.datas;
        (data.max_size, data.chunk.as_ref().copied()?)
    };
    // SAFETY: the types are those of the C headers.
    let (header, crop, turn) = unsafe {
        (
            extra::<Header>(buffer, meta::HEADER),
            extra::<Region>(buffer, meta::CROP),
            extra::<u32>(buffer, meta::TRANSFORM),
        )
    };
    if chunk.flags & CORRUPTED != 0
        || header.is_some_and(|header| header.flags & HEADER_CORRUPTED != 0)
    {
        return None;
    }
    let stride = match u32::try_from(chunk.stride) {
        Ok(0) => format.size.width * 4,
        Ok(stride) => stride,
        // The rows are upside down, which no compositor does.
        Err(_) => return None,
    };
    let offset = chunk.offset.checked_rem(max_size).unwrap_or(chunk.offset);
    let mut state = shared.state.borrow_mut();
    let known = state.buffers.iter_mut().find(|known| known.id == loan.id)?;
    let frame = match &mut known.memory {
        // It says that only the pointer moved. For memory of the GPU the size
        // means nothing, and may always be 0.
        Memory::Shared(_) if chunk.size == 0 => return None,
        Memory::Shared(memory) => {
            let pixels = Pixels {
                memory: memory.clone(),
                offset: offset as usize,
                stride,
                _loan: loan,
            };
            drop(state);
            VideoFrame::from_planes(format.layout, format.size, pixels)
                .inspect_err(|error| tracing::warn!("the screen capture sent a bad frame: {error}"))
                .ok()?
        }
        Memory::Gpu { fd, opened } => {
            let known = opened.take().filter(|known| {
                (known.width, known.height, known.format)
                    == (format.size.width, format.size.height, format.drm)
                    && (known.planes[0].stride, known.planes[0].offset) == (stride, offset)
            });
            let opened = opened.insert(match known {
                Some(known) => known,
                None => Arc::new(DmaBuf {
                    width: format.size.width,
                    height: format.size.height,
                    format: format.drm,
                    modifier: LINEAR,
                    planes: vec![DmaBufPlane {
                        fd: fd.try_clone().ok()?,
                        stride,
                        offset,
                    }],
                }),
            });
            let opened = opened.clone();
            drop(state);
            VideoFrame::from_dma_buf(opened, loan)
        }
        Memory::Unknown => return None,
    };
    let time = header.and_then(|header| u64::try_from(header.time).ok());
    let time = time.filter(|time| *time > 0).map(Duration::from_nanos);
    let frame = frame
        .with_timestamp(time.unwrap_or_else(|| shared.started.elapsed()))
        .with_rotation(rotation(turn.unwrap_or(0)));
    let Some(crop) = crop.filter(|crop| crop.width > 0 && crop.height > 0) else {
        return Some(frame);
    };
    let cut = frame.clone().with_crop(
        u32::try_from(crop.x).ok()?,
        u32::try_from(crop.y).ok()?,
        PhysicalSize::new(crop.width, crop.height),
    );
    Some(cut.unwrap_or(frame))
}

/// `enum spa_meta_videotransform_value`, for a display that is turned. No
/// display is mirrored, so that half of them is left out.
const fn rotation(transform: u32) -> Rotation {
    match transform {
        1 => Rotation::Quarter,
        2 => Rotation::Half,
        3 => Rotation::ThreeQuarters,
        _ => Rotation::None,
    }
}
