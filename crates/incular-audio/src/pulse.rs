//! The few functions of PulseAudio's client libraries that this needs, loaded
//! when the app first uses sound. Nothing links to them, so applications build
//! without their headers and start on systems without them.

use incular_platform::device::DeviceError;
use libloading::os::unix::Library;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    ptr::{null, null_mut},
    sync::OnceLock,
};

pub(super) const ACCESS_DENIED: c_int = 1;
pub(super) const NO_ENTITY: c_int = 5;
pub(super) const CONNECTION_REFUSED: c_int = 6;
pub(super) const CONNECTION_TERMINATED: c_int = 11;

const FLOAT_LE: c_int = 5;
const FLOAT_BE: c_int = 6;
const CHANNELS_MAX: usize = 32;

/// `PA_STREAM_PLAYBACK` and `PA_STREAM_RECORD`.
#[derive(Clone, Copy)]
pub(super) enum Direction {
    Play = 1,
    Record = 2,
}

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
type OnSource = unsafe extern "C" fn(Context, *const SourceInfo, c_int, *mut c_void);
type OnServer = unsafe extern "C" fn(Context, *const ServerInfo, *mut c_void);

const CONTEXT_READY: c_int = 4;
const CONTEXT_FAILED: c_int = 5;
const CONTEXT_NO_AUTOSPAWN: c_int = 1;
const OPERATION_RUNNING: c_int = 0;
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
        pa_simple_read: fn(*mut c_void, *mut c_void, usize, *mut c_int) -> c_int;
        pa_simple_write: fn(*mut c_void, *const c_void, usize, *mut c_int) -> c_int;
    }
    "libpulse.so.0" {
        pa_strerror: fn(c_int) -> *const c_char;
        pa_mainloop_new: fn() -> Loop;
        pa_mainloop_free: fn(Loop);
        pa_mainloop_get_api: fn(Loop) -> *mut c_void;
        pa_mainloop_iterate: fn(Loop, c_int, *mut c_int) -> c_int;
        pa_context_new: fn(*mut c_void, *const c_char) -> Context;
        pa_context_unref: fn(Context);
        pa_context_connect: fn(Context, *const c_char, c_int, *const c_void) -> c_int;
        pa_context_disconnect: fn(Context);
        pa_context_get_state: fn(Context) -> c_int;
        pa_context_errno: fn(Context) -> c_int;
        pa_context_get_source_info_list: fn(Context, OnSource, *mut c_void) -> Operation;
        pa_context_get_server_info: fn(Context, OnServer, *mut c_void) -> Operation;
        pa_operation_get_state: fn(Operation) -> c_int;
        pa_operation_unref: fn(Operation);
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

/// A connection for questions, on the thread that asks.
struct Connection<'a> {
    pulse: &'a Pulse,
    mainloop: Loop,
    context: Context,
}

impl Drop for Connection<'_> {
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

impl Connection<'_> {
    fn error(&self) -> Error {
        // SAFETY: a live context.
        self.pulse
            .error(unsafe { (self.pulse.pa_context_errno)(self.context) })
    }

    /// Handles what the server sent, and waits for it.
    fn wait(&self) -> Result<(), Error> {
        // SAFETY: a live loop, on its thread.
        if unsafe { (self.pulse.pa_mainloop_iterate)(self.mainloop, 1, null_mut()) } < 0 {
            return Err(self.error());
        }
        // SAFETY: a live context.
        if unsafe { (self.pulse.pa_context_get_state)(self.context) } >= CONTEXT_FAILED {
            return Err(self.error());
        }
        Ok(())
    }

    fn finish(&self, operation: Operation) -> Result<(), Error> {
        if operation.is_null() {
            return Err(self.error());
        }
        let mut result = Ok(());
        // SAFETY: a live operation, which this owns.
        unsafe {
            while result.is_ok()
                && (self.pulse.pa_operation_get_state)(operation) == OPERATION_RUNNING
            {
                result = self.wait();
            }
            (self.pulse.pa_operation_unref)(operation);
        }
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

    /// The ids and names of the microphones, the default one first.
    pub(super) fn sources(&self) -> Result<Vec<(String, String)>, Error> {
        let mut found = Found::default();
        let known: *mut c_void = (&raw mut found).cast();
        // SAFETY: the calls are made in the order that the library wants. The
        // callbacks run only inside `wait`, while `found` is alive and unused.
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
            while (self.pa_context_get_state)(context) != CONTEXT_READY {
                connection.wait()?;
            }
            connection.finish((self.pa_context_get_server_info)(context, on_server, known))?;
            connection.finish((self.pa_context_get_source_info_list)(
                context, on_source, known,
            ))?;
        }
        found.sources.sort_by_key(|(id, _)| *id != found.default);
        Ok(found.sources)
    }

    /// Opens a stream that keeps `frames` on the way.
    pub(super) fn open(
        &'static self,
        direction: Direction,
        device: Option<&str>,
        format: Format,
        frames: usize,
    ) -> Result<Stream, Error> {
        let device = device.map(CString::new).transpose();
        let device = device.map_err(|_| self.error(NO_ENTITY))?;
        let bytes = frames * usize::from(format.channels) * size_of::<f32>();
        let bytes = u32::try_from(bytes).unwrap_or(u32::MAX);
        let buffering = Buffering {
            most: u32::MAX,
            target: bytes,
            before_start: u32::MAX,
            least_request: u32::MAX,
            fragment: bytes,
        };
        let title = match direction {
            Direction::Play => c"Sound",
            Direction::Record => c"Microphone",
        };
        let mut code = 0;
        // SAFETY: the strings and structures outlive the call, which copies
        // them.
        let stream = unsafe {
            (self.pa_simple_new)(
                null(),
                application().as_ptr(),
                direction as c_int,
                device.as_ref().map_or(null(), |device| device.as_ptr()),
                title.as_ptr(),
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

/// A `pa_simple`, on the thread that opened it.
pub(super) struct Stream {
    pulse: &'static Pulse,
    stream: *mut c_void,
}

impl Stream {
    /// Waits until all of `samples` is filled.
    pub(super) fn read(&self, samples: &mut [f32]) -> Result<(), Error> {
        let mut code = 0;
        // SAFETY: a live stream, and memory of this size for any bytes.
        let result = unsafe {
            (self.pulse.pa_simple_read)(
                self.stream,
                samples.as_mut_ptr().cast(),
                size_of_val(samples),
                &raw mut code,
            )
        };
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
