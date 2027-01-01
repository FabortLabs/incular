//! An `AudioQueue`. No crate that Incular uses binds it, so the few functions
//! are declared here.

use incular_platform::device::DeviceError;
#[cfg(target_os = "macos")]
use objc2_core_foundation::CFString;
use std::{
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::{null, null_mut},
    slice,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

type Status = i32;

/// `AudioStreamBasicDescription`.
#[repr(C)]
struct Description {
    sample_rate: f64,
    format: u32,
    flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels_per_frame: u32,
    bits_per_channel: u32,
    reserved: u32,
}

/// The start of `AudioQueueBuffer`.
#[repr(C)]
struct Buffer {
    capacity: u32,
    data: *mut c_void,
    size: u32,
}

#[repr(C)]
struct Opaque {
    _private: [u8; 0],
}

type OnHeard =
    unsafe extern "C" fn(*mut c_void, *mut Opaque, *mut Buffer, *const c_void, u32, *const c_void);
type OnPlayed = unsafe extern "C" fn(*mut c_void, *mut Opaque, *mut Buffer);

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioQueueNewInput(
        format: *const Description,
        callback: OnHeard,
        user: *mut c_void,
        run_loop: *const c_void,
        mode: *const c_void,
        flags: u32,
        queue: *mut *mut Opaque,
    ) -> Status;
    fn AudioQueueNewOutput(
        format: *const Description,
        callback: OnPlayed,
        user: *mut c_void,
        run_loop: *const c_void,
        mode: *const c_void,
        flags: u32,
        queue: *mut *mut Opaque,
    ) -> Status;
    fn AudioQueueAllocateBuffer(queue: *mut Opaque, size: u32, buffer: *mut *mut Buffer) -> Status;
    fn AudioQueueEnqueueBuffer(
        queue: *mut Opaque,
        buffer: *mut Buffer,
        packets: u32,
        descriptions: *const c_void,
    ) -> Status;
    fn AudioQueueStart(queue: *mut Opaque, time: *const c_void) -> Status;
    fn AudioQueuePause(queue: *mut Opaque) -> Status;
    fn AudioQueueDispose(queue: *mut Opaque, immediate: u8) -> Status;
    #[cfg(target_os = "macos")]
    fn AudioQueueSetProperty(
        queue: *mut Opaque,
        property: u32,
        data: *const c_void,
        size: u32,
    ) -> Status;
}

/// `kAudioFormatLinearPCM`, `'lpcm'`.
const LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
/// `kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked`.
const PACKED_FLOAT: u32 = 1 | 8;
/// `kAudioQueueProperty_CurrentDevice`, `'aqcd'`.
#[cfg(target_os = "macos")]
const CURRENT_DEVICE: u32 = u32::from_be_bytes(*b"aqcd");
/// `'!dev'` and `'!obj'`: the device or object is gone.
#[cfg(target_os = "macos")]
const BAD_DEVICE: [u32; 2] = [u32::from_be_bytes(*b"!dev"), u32::from_be_bytes(*b"!obj")];

const BUFFERS: usize = 3;

fn check(status: Status) -> Result<(), DeviceError> {
    if status == 0 {
        return Ok(());
    }
    let code = status.cast_unsigned();
    let letters = code.to_be_bytes();
    let name = if letters.iter().all(|letter| (32..127).contains(letter)) {
        String::from_utf8_lossy(&letters).into_owned()
    } else {
        status.to_string()
    };
    Err(DeviceError::Platform {
        code: status.into(),
        message: format!("the audio queue failed: {name}"),
    })
}

/// Answers whether to go on.
type Each = Box<dyn FnMut(&mut [f32]) -> bool + Send>;

/// What happens to each buffer. Only the queue's thread uses it, and before
/// the start the thread that opens the queue.
struct Work {
    each: Each,
    fail: Fail,
    is_over: Arc<AtomicBool>,
}

/// Tells the app that the sound or the microphone ended by itself.
pub(super) type Fail = Arc<dyn Fn(DeviceError) + Send + Sync>;

pub(super) struct Queue {
    queue: *mut Opaque,
    work: *mut Work,
    fail: Fail,
    is_paused: AtomicBool,
    /// All was played, or the app's closure panicked.
    #[cfg(target_os = "ios")]
    is_over: Arc<AtomicBool>,
}

// SAFETY: the functions of an audio queue may be called from any thread. The
// queue's own thread alone uses `work` between the start and the end.
unsafe impl Send for Queue {}
// SAFETY: as above.
unsafe impl Sync for Queue {}

impl Queue {
    fn new(work: Work) -> Self {
        Self {
            queue: null_mut(),
            fail: work.fail.clone(),
            #[cfg(target_os = "ios")]
            is_over: work.is_over.clone(),
            work: Box::into_raw(Box::new(work)),
            is_paused: AtomicBool::new(false),
        }
    }

    /// Hands what the microphone hears to `heard`, about `frames` at a time.
    pub(super) fn record(
        sample_rate: u32,
        channels: u16,
        frames: usize,
        heard: impl Fn(&[f32]) + Send + 'static,
        fail: impl Fn(DeviceError) + Send + Sync + 'static,
    ) -> Result<Self, DeviceError> {
        let mut queue = Self::new(Work {
            each: Box::new(move |samples| {
                heard(samples);
                true
            }),
            fail: Arc::new(fail),
            is_over: Arc::default(),
        });
        let format = description(sample_rate, channels);
        // SAFETY: the format outlives the call, and `work` the queue. Without
        // a run loop the callback runs on the queue's own thread.
        check(unsafe {
            AudioQueueNewInput(
                &raw const format,
                on_heard,
                queue.work.cast(),
                null(),
                null(),
                0,
                &raw mut queue.queue,
            )
        })?;
        for _ in 0..BUFFERS {
            let buffer = queue.allocate(frames, channels)?;
            // SAFETY: a buffer of this queue.
            check(unsafe { AudioQueueEnqueueBuffer(queue.queue, buffer, 0, null()) })?;
        }
        Ok(queue)
    }

    /// Plays what `fill` makes, `frames` at a time, until it answers `false`.
    pub(super) fn play(
        sample_rate: u32,
        channels: u16,
        frames: usize,
        fill: impl FnMut(&mut [f32]) -> bool + Send + 'static,
        fail: impl Fn(DeviceError) + Send + Sync + 'static,
    ) -> Result<Self, DeviceError> {
        let mut queue = Self::new(Work {
            each: Box::new(fill),
            fail: Arc::new(fail),
            is_over: Arc::default(),
        });
        let format = description(sample_rate, channels);
        // SAFETY: as in `record`.
        check(unsafe {
            AudioQueueNewOutput(
                &raw const format,
                on_played,
                queue.work.cast(),
                null(),
                null(),
                0,
                &raw mut queue.queue,
            )
        })?;
        for _ in 0..BUFFERS {
            let buffer = queue.allocate(frames, channels)?;
            // SAFETY: a buffer of this queue, which has not started, so nobody
            // else uses `work`.
            unsafe { on_played(queue.work.cast(), queue.queue, buffer) };
        }
        Ok(queue)
    }

    fn allocate(&self, frames: usize, channels: u16) -> Result<*mut Buffer, DeviceError> {
        let size = frames * usize::from(channels) * size_of::<f32>();
        let size = u32::try_from(size).unwrap_or(u32::MAX);
        let mut buffer = null_mut();
        // SAFETY: a live queue, which also frees the buffer.
        check(unsafe { AudioQueueAllocateBuffer(self.queue, size, &raw mut buffer) })?;
        Ok(buffer)
    }

    pub(super) fn start(&self) -> Result<(), DeviceError> {
        // SAFETY: a live queue.
        check(unsafe { AudioQueueStart(self.queue, null()) })
    }

    pub(super) fn set_paused(&self, paused: bool) {
        self.is_paused.store(paused, Ordering::Relaxed);
        if paused {
            // SAFETY: a live queue.
            unsafe { AudioQueuePause(self.queue) };
        } else if let Err(error) = self.start() {
            if cfg!(target_os = "ios") {
                // A phone call may have the speakers. The session goes on.
                tracing::warn!("cannot go on with the sound yet: {error}");
            } else {
                self.fail(error);
            }
        }
    }

    /// Whether the app wants sound now, or listens.
    #[cfg(target_os = "ios")]
    pub(super) fn is_wanted(&self) -> bool {
        !self.is_paused.load(Ordering::Relaxed) && !self.is_over.load(Ordering::Relaxed)
    }

    pub(super) fn fail(&self, error: DeviceError) {
        (self.fail)(error);
    }

    /// What to call when the system says that it ended.
    #[cfg(target_os = "macos")]
    pub(super) fn failure(&self) -> Fail {
        self.fail.clone()
    }

    /// Takes the device with this id, before the start.
    #[cfg(target_os = "macos")]
    pub(super) fn set_device(&self, id: &str) -> Result<(), DeviceError> {
        let id = CFString::from_str(id);
        let id: *const CFString = &raw const *id;
        // SAFETY: the property is a `CFStringRef`, which the queue retains.
        let status = unsafe {
            AudioQueueSetProperty(
                self.queue,
                CURRENT_DEVICE,
                (&raw const id).cast(),
                size_of_val(&id) as u32,
            )
        };
        if BAD_DEVICE.contains(&status.cast_unsigned()) {
            return Err(DeviceError::Unavailable);
        }
        check(status)
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        // SAFETY: disposing at once waits for the callbacks, so that nobody
        // uses `work` afterwards, which came from `Box::into_raw`.
        unsafe {
            if !self.queue.is_null() {
                AudioQueueDispose(self.queue, 1);
            }
            drop(Box::from_raw(self.work));
        }
    }
}

fn description(sample_rate: u32, channels: u16) -> Description {
    let frame = u32::from(channels) * 4;
    Description {
        sample_rate: sample_rate.into(),
        format: LINEAR_PCM,
        flags: PACKED_FLOAT,
        bytes_per_packet: frame,
        frames_per_packet: 1,
        bytes_per_frame: frame,
        channels_per_frame: channels.into(),
        bits_per_channel: 32,
        reserved: 0,
    }
}

/// Runs the work on a buffer and gives it back to the queue.
///
/// # Safety
///
/// `user` is the `Work` of this live queue, and `size` bytes of the buffer are
/// ours.
unsafe fn turn(user: *mut c_void, queue: *mut Opaque, buffer: *mut Buffer, size: u32) {
    // SAFETY: the caller's promise. The queue aligns its buffers, and every bit
    // pattern is an `f32`.
    unsafe {
        let work = &mut *user.cast::<Work>();
        let length = size as usize / size_of::<f32>();
        let samples = slice::from_raw_parts_mut((*buffer).data.cast::<f32>(), length);
        // C cannot unwind.
        match catch_unwind(AssertUnwindSafe(|| (work.each)(samples))) {
            Ok(true) => {
                if let Err(error) = check(AudioQueueEnqueueBuffer(queue, buffer, 0, null())) {
                    (work.fail)(error);
                }
            }
            // The queue runs dry.
            Ok(false) => work.is_over.store(true, Ordering::Relaxed),
            Err(_) => {
                work.is_over.store(true, Ordering::Relaxed);
                (work.fail)(DeviceError::Stopped);
            }
        }
    }
}

unsafe extern "C" fn on_heard(
    user: *mut c_void,
    queue: *mut Opaque,
    buffer: *mut Buffer,
    _time: *const c_void,
    _packets: u32,
    _descriptions: *const c_void,
) {
    // SAFETY: the queue calls this with its own, and says how much it filled.
    unsafe { turn(user, queue, buffer, (*buffer).size) };
}

unsafe extern "C" fn on_played(user: *mut c_void, queue: *mut Opaque, buffer: *mut Buffer) {
    // SAFETY: as above; all of the buffer is free to fill.
    unsafe {
        let capacity = (*buffer).capacity;
        (*buffer).size = capacity;
        turn(user, queue, buffer, capacity);
    }
}
