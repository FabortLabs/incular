//! The few functions of PulseAudio's client libraries that this needs, loaded
//! when the app first uses sound. Nothing links to them, so applications build
//! without their headers and start on systems without them.

use crate::samples::frames_in;
use incular_platform::device::DeviceError;
use libloading::os::unix::Library;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    ptr::null,
    slice,
    sync::OnceLock,
    time::{Duration, Instant},
};

pub(super) const ACCESS_DENIED: c_int = 1;
pub(super) const NO_ENTITY: c_int = 5;
pub(super) const CONNECTION_REFUSED: c_int = 6;
pub(super) const TIMEOUT: c_int = 8;
pub(super) const CONNECTION_TERMINATED: c_int = 11;
pub(super) const KILLED: c_int = 12;

const FLOAT_LE: c_int = 5;
const FLOAT_BE: c_int = 6;
const CHANNELS_MAX: usize = 32;

/// How long the server may take to answer.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long a wait takes at most, so that a thread notices that nobody wants it
/// any more, in microseconds.
const TURN: c_int = 100_000;
/// After this long without sound, a microphone may be gone.
const SILENCE: Duration = Duration::from_secs(1);

/// `pa_sample_spec`.
#[derive(Clone, Copy)]
#[repr(C)]
pub(super) struct Format {
    format: c_int,
    rate: u32,
    channels: u8,
}

impl Format {
    pub(super) fn new(rate: u32, channels: u16) -> Self {
        Self {
            format: if cfg!(target_endian = "little") {
                FLOAT_LE
            } else {
                FLOAT_BE
            },
            rate,
            channels: u8::try_from(channels).unwrap_or(2),
        }
    }
}

/// `pa_buffer_attr`, in bytes. `u32::MAX` leaves one to the server.
#[repr(C)]
struct Buffering {
    most: u32,
    target: u32,
    before_start: u32,
    least_request: u32,
    fragment: u32,
}

impl Buffering {
    fn new(format: Format, frames: usize) -> Self {
        let bytes = frames * usize::from(format.channels) * size_of::<f32>();
        let bytes = u32::try_from(bytes).unwrap_or(u32::MAX);
        Self {
            most: u32::MAX,
            target: bytes,
            before_start: u32::MAX,
            least_request: u32::MAX,
            fragment: bytes,
        }
    }
}

/// The start of `pa_source_info`.
#[repr(C)]
struct SourceInfo {
    name: *const c_char,
    index: u32,
    description: *const c_char,
    format: Format,
    /// The number of channels, then as many places as there can be.
    channel_map: [u32; 1 + CHANNELS_MAX],
    module: u32,
    volume: [u32; 1 + CHANNELS_MAX],
    mute: c_int,
    monitor_of_sink: u32,
}

/// The start of `pa_server_info`.
#[repr(C)]
struct ServerInfo {
    user: *const c_char,
    host: *const c_char,
    version: *const c_char,
    name: *const c_char,
    format: Format,
    default_sink: *const c_char,
    default_source: *const c_char,
}

type Loop = *mut c_void;
type Context = *mut c_void;
type Operation = *mut c_void;
type RawStream = *mut c_void;
type OnSource = unsafe extern "C" fn(Context, *const SourceInfo, c_int, *mut c_void);
type OnServer = unsafe extern "C" fn(Context, *const ServerInfo, *mut c_void);

const CONTEXT_READY: c_int = 4;
const CONTEXT_FAILED: c_int = 5;
const CONTEXT_NO_AUTOSPAWN: c_int = 1;
const OPERATION_RUNNING: c_int = 0;
const PLAYBACK: c_int = 1;
const STREAM_READY: c_int = 2;
const STREAM_DONT_MOVE: c_int = 0x200;
const STREAM_ADJUST_LATENCY: c_int = 0x2000;
const NO_INDEX: u32 = u32::MAX;

macro_rules! functions {
    ($($library:literal { $($name:ident: fn($($argument:ty),*) $(-> $result:ty)?;)* })*) => {
        pub(super) struct Pulse {
            $($($name: unsafe extern "C" fn($($argument),*) $(-> $result)?,)*)*
            /// Never unloaded, because this lives in a `static`.
            _libraries: Vec<Library>,
        }

        impl Pulse {
            fn load() -> Result<Self, libloading::Error> {
                // SAFETY: the system's own libraries, whose initializers have
                // no requirements, and the signatures of their headers.
                unsafe {
                    let mut libraries = Vec::new();
                    $(
                        let library = Library::new($library)?;
                        $(let $name = *library.get(concat!(stringify!($name), "\0").as_bytes())?;)*
                        libraries.push(library);
                    )*
                    Ok(Self {
                        $($($name,)*)*
                        _libraries: libraries,
                    })
                }
            }
        }
    };
}

functions! {
    "libpulse-simple.so.0" {
        pa_simple_new: fn(*const c_char, *const c_char, c_int, *const c_char, *const c_char, *const Format, *const c_void, *const Buffering, *mut c_int) -> *mut c_void;
        pa_simple_free: fn(*mut c_void);
        pa_simple_drain: fn(*mut c_void, *mut c_int) -> c_int;
        pa_simple_get_latency: fn(*mut c_void, *mut c_int) -> u64;
        pa_simple_write: fn(*mut c_void, *const c_void, usize, *mut c_int) -> c_int;
    }
    "libpulse.so.0" {
        pa_strerror: fn(c_int) -> *const c_char;
        pa_mainloop_new: fn() -> Loop;
        pa_mainloop_free: fn(Loop);
        pa_mainloop_get_api: fn(Loop) -> *mut c_void;
        pa_mainloop_prepare: fn(Loop, c_int) -> c_int;
        pa_mainloop_poll: fn(Loop) -> c_int;
        pa_mainloop_dispatch: fn(Loop) -> c_int;
        pa_context_new: fn(*mut c_void, *const c_char) -> Context;
        pa_context_unref: fn(Context);
        pa_context_connect: fn(Context, *const c_char, c_int, *const c_void) -> c_int;
        pa_context_disconnect: fn(Context);
        pa_context_get_state: fn(Context) -> c_int;
        pa_context_errno: fn(Context) -> c_int;
        pa_context_get_source_info_list: fn(Context, OnSource, *mut c_void) -> Operation;
        pa_context_get_source_info_by_index: fn(Context, u32, OnSource, *mut c_void) -> Operation;
        pa_context_get_server_info: fn(Context, OnServer, *mut c_void) -> Operation;
        pa_operation_get_state: fn(Operation) -> c_int;
        pa_operation_unref: fn(Operation);
        pa_stream_new: fn(Context, *const c_char, *const Format, *const c_void) -> RawStream;
        pa_stream_unref: fn(RawStream);
        pa_stream_connect_record: fn(RawStream, *const c_char, *const Buffering, c_int) -> c_int;
        pa_stream_disconnect: fn(RawStream) -> c_int;
        pa_stream_get_state: fn(RawStream) -> c_int;
        pa_stream_get_device_index: fn(RawStream) -> u32;
        pa_stream_peek: fn(RawStream, *mut *const c_void, *mut usize) -> c_int;
        pa_stream_drop: fn(RawStream) -> c_int;
    }
}

#[derive(Debug)]
pub(super) struct Error {
    pub(super) code: c_int,
    pub(super) message: String,
}

/// # Safety
///
/// `text` is null, or a C string that lives through the call.
unsafe fn string(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: the caller's promise.
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

/// What the lists of the server told.
#[derive(Default)]
struct Found {
    sources: Vec<(String, String)>,
    default: String,
}

unsafe extern "C" fn on_source(
    _context: Context,
    info: *const SourceInfo,
    end: c_int,
    found: *mut c_void,
) {
    if end != 0 || info.is_null() {
        return;
    }
    // SAFETY: the server's list is valid for this call, and `found` is what
    // `sources` passed and does not touch meanwhile.
    unsafe {
        // Others hear what a speaker plays.
        if (*info).monitor_of_sink == NO_INDEX {
            let source = (string((*info).name), string((*info).description));
            (*found.cast::<Found>()).sources.push(source);
        }
    }
}

unsafe extern "C" fn on_server(_context: Context, info: *const ServerInfo, found: *mut c_void) {
    if info.is_null() {
        return;
    }
    // SAFETY: as above.
    unsafe { (*found.cast::<Found>()).default = string((*info).default_source) };
}

/// A connection to the server, on the thread that uses it.
struct Connection {
    pulse: &'static Pulse,
    mainloop: Loop,
    context: Context,
}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: both came from the matching `new`, and nothing uses them
        // any more.
        unsafe {
            if !self.context.is_null() {
                (self.pulse.pa_context_disconnect)(self.context);
                (self.pulse.pa_context_unref)(self.context);
            }
            (self.pulse.pa_mainloop_free)(self.mainloop);
        }
    }
}

impl Connection {
    fn error(&self) -> Error {
        // SAFETY: a live context.
        self.pulse
            .error(unsafe { (self.pulse.pa_context_errno)(self.context) })
    }

    /// Waits a little for what the server sends, and handles it.
    fn turn(&self) -> Result<(), Error> {
        // SAFETY: a live loop, on its thread, in the order that it wants.
        let turned = unsafe {
            (self.pulse.pa_mainloop_prepare)(self.mainloop, TURN) >= 0
                && (self.pulse.pa_mainloop_poll)(self.mainloop) >= 0
                && (self.pulse.pa_mainloop_dispatch)(self.mainloop) >= 0
        };
        // SAFETY: a live context.
        if !turned || unsafe { (self.pulse.pa_context_get_state)(self.context) } >= CONTEXT_FAILED {
            return Err(self.error());
        }
        Ok(())
    }

    /// Takes turns until `is_done`.
    fn wait(&self, mut is_done: impl FnMut() -> Result<bool, Error>) -> Result<(), Error> {
        let start = Instant::now();
        while !is_done()? {
            if start.elapsed() > PATIENCE {
                return Err(self.pulse.error(TIMEOUT));
            }
            self.turn()?;
        }
        Ok(())
    }

    fn finish(&self, operation: Operation) -> Result<(), Error> {
        if operation.is_null() {
            return Err(self.error());
        }
        // SAFETY: a live operation, which this owns.
        let result = self.wait(|| {
            Ok(unsafe { (self.pulse.pa_operation_get_state)(operation) } != OPERATION_RUNNING)
        });
        // SAFETY: as above.
        unsafe { (self.pulse.pa_operation_unref)(operation) };
        result
    }
}

impl Pulse {
    /// Answers [`DeviceError::Unavailable`] where it is not installed.
    pub(super) fn get() -> Result<&'static Self, DeviceError> {
        static PULSE: OnceLock<Option<Pulse>> = OnceLock::new();
        PULSE
            .get_or_init(|| {
                Self::load()
                    .inspect_err(|error| tracing::warn!("there is no PulseAudio: {error}"))
                    .ok()
            })
            .as_ref()
            .ok_or(DeviceError::Unavailable)
    }

    fn error(&self, code: c_int) -> Error {
        Error {
            code,
            // SAFETY: a constant for every number.
            message: unsafe { string((self.pa_strerror)(code)) },
        }
    }

    fn connect(&'static self) -> Result<Connection, Error> {
        // SAFETY: the calls are made in the order that the library wants.
        unsafe {
            let mainloop = (self.pa_mainloop_new)();
            let api = (self.pa_mainloop_get_api)(mainloop);
            let connection = Connection {
                pulse: self,
                mainloop,
                context: (self.pa_context_new)(api, application().as_ptr()),
            };
            let context = connection.context;
            if (self.pa_context_connect)(context, null(), CONTEXT_NO_AUTOSPAWN, null()) < 0 {
                return Err(connection.error());
            }
            connection.wait(|| Ok((self.pa_context_get_state)(context) == CONTEXT_READY))?;
            Ok(connection)
        }
    }

    /// The ids and names of the microphones, the default one first.
    pub(super) fn sources(&'static self) -> Result<Vec<(String, String)>, Error> {
        let mut found = Found::default();
        let known: *mut c_void = (&raw mut found).cast();
        {
            // Dropped before `found`, which the callbacks write to.
            let connection = self.connect()?;
            let context = connection.context;
            // SAFETY: a live context. The callbacks run only inside `finish`,
            // while nothing else uses `found`.
            unsafe {
                connection.finish((self.pa_context_get_server_info)(context, on_server, known))?;
                connection.finish((self.pa_context_get_source_info_list)(
                    context, on_source, known,
                ))?;
            }
        }
        found.sources.sort_by_key(|(id, _)| *id != found.default);
        Ok(found.sources)
    }

    /// Opens a microphone that brings `frames` at a time: `device`, or the
    /// default one, which the user may change. With `stays`, no other takes
    /// its place.
    pub(super) fn record(
        &'static self,
        device: Option<&str>,
        stays: bool,
        format: Format,
        frames: usize,
    ) -> Result<Recorder, Error> {
        let device = device.map(CString::new).transpose();
        let device = device.map_err(|_| self.error(NO_ENTITY))?;
        let buffering = Buffering::new(format, frames);
        let flags = STREAM_ADJUST_LATENCY | if stays { STREAM_DONT_MOVE } else { 0 };
        let connection = self.connect()?;
        // SAFETY: the strings and structures outlive the calls, which copy
        // them. The recorder frees the stream.
        unsafe {
            let stream = (self.pa_stream_new)(
                connection.context,
                c"Microphone".as_ptr(),
                &raw const format,
                null(),
            );
            if stream.is_null() {
                return Err(connection.error());
            }
            let mut recorder = Recorder {
                stream,
                connection,
                index: NO_INDEX,
                source: None,
                last: Instant::now(),
            };
            let name = device.as_ref().map_or(null(), |device| device.as_ptr());
            if (self.pa_stream_connect_record)(stream, name, &raw const buffering, flags) < 0 {
                return Err(recorder.connection.error());
            }
            recorder.connection.wait(|| recorder.is_ready())?;
            recorder.look()?;
            Ok(recorder)
        }
    }

    /// Opens a stream to the speakers that keeps `frames` on the way.
    pub(super) fn play(&'static self, format: Format, frames: usize) -> Result<Stream, Error> {
        let buffering = Buffering::new(format, frames);
        let mut code = 0;
        // SAFETY: the strings and structures outlive the call, which copies
        // them.
        let stream = unsafe {
            (self.pa_simple_new)(
                null(),
                application().as_ptr(),
                PLAYBACK,
                null(),
                c"Sound".as_ptr(),
                &raw const format,
                null(),
                &raw const buffering,
                &raw mut code,
            )
        };
        if stream.is_null() {
            return Err(self.error(code));
        }
        Ok(Stream {
            pulse: self,
            stream,
            rate: format.rate,
        })
    }
}

/// What the system's mixer calls the app.
fn application() -> &'static CStr {
    static NAME: OnceLock<CString> = OnceLock::new();
    NAME.get_or_init(|| {
        let program = std::env::current_exe().ok();
        let name = program.as_deref().and_then(|program| program.file_stem());
        name.and_then(|name| CString::new(name.to_string_lossy().as_bytes()).ok())
            .unwrap_or_else(|| c"Incular".to_owned())
    })
}

/// An open microphone, on the thread that opened it.
pub(super) struct Recorder {
    stream: RawStream,
    connection: Connection,
    /// The server's number for the source that it hears.
    index: u32,
    /// The id and name of that source, or `None` if it is no microphone.
    pub(super) source: Option<(String, String)>,
    /// When it last heard something.
    last: Instant,
}

impl Recorder {
    fn is_ready(&self) -> Result<bool, Error> {
        let pulse = self.connection.pulse;
        // SAFETY: a live stream.
        match unsafe { (pulse.pa_stream_get_state)(self.stream) } {
            STREAM_READY => Ok(true),
            state if state < STREAM_READY => Ok(false),
            // SAFETY: a live context.
            _ => Err(
                match unsafe { (pulse.pa_context_errno)(self.connection.context) } {
                    // The server closed it in good order, with its source.
                    0 => pulse.error(KILLED),
                    code => pulse.error(code),
                },
            ),
        }
    }

    /// Finds out what it hears now.
    ///
    /// The server moves a stream when its source goes away or the user picks
    /// another. That may be a monitor, which hears what the speakers play.
    fn look(&mut self) -> Result<(), Error> {
        let pulse = self.connection.pulse;
        loop {
            // SAFETY: a live stream.
            self.index = unsafe { (pulse.pa_stream_get_device_index)(self.stream) };
            let mut found = Found::default();
            if self.index != NO_INDEX {
                // SAFETY: as in `sources`, but for a wait that fails: then the
                // library may still know `found`, and is not run again,
                // because an error ends the recorder.
                self.connection.finish(unsafe {
                    (pulse.pa_context_get_source_info_by_index)(
                        self.connection.context,
                        self.index,
                        on_source,
                        (&raw mut found).cast(),
                    )
                })?;
            }
            self.source = found.sources.pop();
            self.last = Instant::now();
            // SAFETY: a live stream.
            if self.index == unsafe { (pulse.pa_stream_get_device_index)(self.stream) } {
                return Ok(());
            }
        }
    }

    /// Waits a little, and hands over what the microphone heard. An error ends
    /// the recorder.
    pub(super) fn read(&mut self, heard: impl FnMut(&[f32])) -> Result<(), Error> {
        self.connection.turn()?;
        self.is_ready()?;
        // SAFETY: a live stream.
        let index = unsafe { (self.connection.pulse.pa_stream_get_device_index)(self.stream) };
        let has_moved = index != self.index;
        if has_moved || self.last.elapsed() > SILENCE {
            self.look()?;
            if self.source.is_none() {
                return Err(self.connection.pulse.error(NO_ENTITY));
            }
        }
        if has_moved {
            // Some of it may be from the one before.
            return self.take(|_| {}).map(drop);
        }
        if self.take(heard)? {
            self.last = Instant::now();
        }
        Ok(())
    }

    /// Takes all that is there, and answers whether there was something.
    fn take(&self, mut heard: impl FnMut(&[f32])) -> Result<bool, Error> {
        let pulse = self.connection.pulse;
        let mut has_some = false;
        loop {
            let (mut data, mut size) = (null(), 0);
            // SAFETY: a live stream. The memory is ours until the `drop`, whole
            // frames of our format, for which every bit pattern is an `f32`.
            unsafe {
                if (pulse.pa_stream_peek)(self.stream, &raw mut data, &raw mut size) < 0 {
                    return Err(self.connection.error());
                }
                if size == 0 {
                    return Ok(has_some);
                }
                has_some = true;
                let length = size / size_of::<f32>();
                if data.is_null() {
                    // The server lost these.
                    heard(&vec![0.; length]);
                } else if data.cast::<f32>().is_aligned() {
                    heard(slice::from_raw_parts(data.cast(), length));
                } else {
                    let bytes = slice::from_raw_parts(data.cast::<u8>(), size);
                    let (samples, _) = bytes.as_chunks();
                    heard(
                        &samples
                            .iter()
                            .copied()
                            .map(f32::from_ne_bytes)
                            .collect::<Vec<_>>(),
                    );
                }
                (pulse.pa_stream_drop)(self.stream);
            }
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // SAFETY: from `pa_stream_new`, and nothing uses it any more. The
        // connection goes afterwards.
        unsafe {
            (self.connection.pulse.pa_stream_disconnect)(self.stream);
            (self.connection.pulse.pa_stream_unref)(self.stream);
        }
    }
}

/// A `pa_simple` that plays, on the thread that opened it.
pub(super) struct Stream {
    pulse: &'static Pulse,
    stream: *mut c_void,
    rate: u32,
}

impl Stream {
    /// How many frames are still on their way to the speakers.
    pub(super) fn waiting(&self) -> Result<usize, Error> {
        let mut code = 0;
        // SAFETY: a live stream.
        let time = unsafe { (self.pulse.pa_simple_get_latency)(self.stream, &raw mut code) };
        if time == u64::MAX {
            return Err(self.pulse.error(code));
        }
        Ok(frames_in(Duration::from_micros(time), self.rate))
    }

    /// Waits until all was heard.
    pub(super) fn drain(&self) -> Result<(), Error> {
        let mut code = 0;
        // SAFETY: a live stream.
        let result = unsafe { (self.pulse.pa_simple_drain)(self.stream, &raw mut code) };
        (result >= 0)
            .then_some(())
            .ok_or_else(|| self.pulse.error(code))
    }

    /// Waits until the server has room for all of `samples`.
    pub(super) fn write(&self, samples: &[f32]) -> Result<(), Error> {
        let mut code = 0;
        // SAFETY: a live stream, and memory of this size.
        let result = unsafe {
            (self.pulse.pa_simple_write)(
                self.stream,
                samples.as_ptr().cast(),
                size_of_val(samples),
                &raw mut code,
            )
        };
        (result >= 0)
            .then_some(())
            .ok_or_else(|| self.pulse.error(code))
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: from `pa_simple_new`, and nothing uses it any more.
        unsafe { (self.pulse.pa_simple_free)(self.stream) };
    }
}
