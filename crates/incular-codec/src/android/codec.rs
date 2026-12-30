//! `AMediaCodec` in the way in which its thread uses it: it is asked for
//! buffers, and calls nobody.

use incular_platform::device::DeviceError;
use ndk::{media::media_format::MediaFormat, native_window::NativeWindow};
use ndk_sys::{
    AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG, AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM,
    AMEDIACODEC_BUFFER_FLAG_KEY_FRAME, AMEDIACODEC_CONFIGURE_FLAG_ENCODE,
    AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED, AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED,
    AMEDIACODEC_INFO_TRY_AGAIN_LATER, AMediaCodec, AMediaCodec_configure,
    AMediaCodec_createCodecByName, AMediaCodec_createDecoderByType,
    AMediaCodec_createEncoderByType, AMediaCodec_delete, AMediaCodec_dequeueInputBuffer,
    AMediaCodec_dequeueOutputBuffer, AMediaCodec_getInputBuffer, AMediaCodec_getOutputBuffer,
    AMediaCodec_getOutputFormat, AMediaCodec_queueInputBuffer, AMediaCodec_releaseOutputBuffer,
    AMediaCodec_releaseOutputBufferAtTime, AMediaCodec_setParameters, AMediaCodec_start,
    AMediaCodecBufferInfo, AMediaFormat, media_status_t,
};
use std::{
    ffi::CString,
    ptr::{self, NonNull},
    slice,
    sync::OnceLock,
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Direction {
    Decode,
    Encode,
}

/// Dropping it stops it and frees its buffers. The pictures that it drew stay.
pub(super) struct MediaCodec(NonNull<AMediaCodec>);

fn check(status: media_status_t) -> Result<(), DeviceError> {
    match status {
        media_status_t::AMEDIA_OK => Ok(()),
        // All codecs of the hardware are in use, or another app got this one.
        media_status_t::AMEDIACODEC_ERROR_INSUFFICIENT_RESOURCE
        | media_status_t::AMEDIACODEC_ERROR_RECLAIMED => Err(DeviceError::Busy),
        media_status_t(code) => Err(DeviceError::Platform {
            code: code.into(),
            message: "MediaCodec failed".into(),
        }),
    }
}

/// What the calls for a buffer answer: an index, or an error. Two errors are
/// positive too.
fn index(answer: isize) -> Result<usize, DeviceError> {
    let status = media_status_t(i32::try_from(answer).unwrap_or(i32::MIN));
    let is_error = matches!(
        status,
        media_status_t::AMEDIACODEC_ERROR_INSUFFICIENT_RESOURCE
            | media_status_t::AMEDIACODEC_ERROR_RECLAIMED
    );
    match usize::try_from(answer) {
        Ok(index) if !is_error => Ok(index),
        _ => Err(check(status).err().unwrap_or(DeviceError::Stopped)),
    }
}

fn micros(time: Duration) -> i64 {
    i64::try_from(time.as_micros()).unwrap_or(i64::MAX)
}

impl MediaCodec {
    /// The one that Android prefers for a type. `None` if there is none.
    pub(super) fn preferred(mime: &str, direction: Direction) -> Option<Self> {
        let mime = CString::new(mime).ok()?;
        // SAFETY: the text ends with a zero, and is only read during the call.
        NonNull::new(unsafe {
            match direction {
                Direction::Decode => AMediaCodec_createDecoderByType(mime.as_ptr()),
                Direction::Encode => AMediaCodec_createEncoderByType(mime.as_ptr()),
            }
        })
        .map(Self)
    }

    pub(super) fn named(name: &str) -> Option<Self> {
        let name = CString::new(name).ok()?;
        // SAFETY: as above.
        NonNull::new(unsafe { AMediaCodec_createCodecByName(name.as_ptr()) }).map(Self)
    }

    /// Decoders draw to `window` if there is one.
    pub(super) fn start(
        &self,
        format: &MediaFormat,
        window: Option<&NativeWindow>,
        direction: Direction,
    ) -> Result<(), DeviceError> {
        let window = window.map_or(ptr::null_mut(), |window| window.ptr().as_ptr());
        let flags = match direction {
            Direction::Decode => 0,
            Direction::Encode => AMEDIACODEC_CONFIGURE_FLAG_ENCODE as u32,
        };
        // SAFETY: the codec is alive. It copies the format and takes a reference
        // to the window.
        unsafe {
            check(AMediaCodec_configure(
                self.0.as_ptr(),
                format.as_ptr(),
                window,
                ptr::null_mut(),
                flags,
            ))?;
            check(AMediaCodec_start(self.0.as_ptr()))
        }
    }

    /// An empty buffer to fill. `None` if none became free for as long as
    /// `patience`.
    pub(super) fn input(&self, patience: Duration) -> Result<Option<Input<'_>>, DeviceError> {
        // SAFETY: the codec is alive.
        let answer = unsafe { AMediaCodec_dequeueInputBuffer(self.0.as_ptr(), micros(patience)) };
        if answer == AMEDIACODEC_INFO_TRY_AGAIN_LATER as isize {
            return Ok(None);
        }
        let index = index(answer)?;
        Ok(Some(Input { codec: self, index }))
    }

    /// What the codec has made next, after no more than `patience`.
    pub(super) fn output(&self, patience: Duration) -> Result<Answer<'_>, DeviceError> {
        const NOTHING: isize = AMEDIACODEC_INFO_TRY_AGAIN_LATER as isize;
        const NEW_FORMAT: isize = AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED as isize;
        const NEW_BUFFERS: isize = AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED as isize;
        let mut info = AMediaCodecBufferInfo {
            offset: 0,
            size: 0,
            presentationTimeUs: 0,
            flags: 0,
        };
        // SAFETY: the codec is alive, and `info` is written during the call.
        let answer = unsafe {
            AMediaCodec_dequeueOutputBuffer(self.0.as_ptr(), &raw mut info, micros(patience))
        };
        match answer {
            NOTHING => Ok(Answer::Nothing),
            // The buffers are looked up one by one, so new ones do not matter.
            NEW_FORMAT | NEW_BUFFERS => Ok(Answer::NewFormat),
            _ => Ok(Answer::Output(Output {
                codec: self,
                index: index(answer)?,
                info,
            })),
        }
    }

    pub(super) fn output_format(&self) -> Option<MediaFormat> {
        // SAFETY: the codec is alive, and the format is a new one of ours.
        unsafe {
            NonNull::new(AMediaCodec_getOutputFormat(self.0.as_ptr()))
                .map(|format| MediaFormat::from_ptr(format))
        }
    }

    /// How the input buffers are laid out. `None` before Android 9, which cannot
    /// tell.
    pub(super) fn input_format(&self) -> Option<MediaFormat> {
        let get = get_input_format()?;
        // SAFETY: the codec is alive, and the format is a new one of ours.
        unsafe { NonNull::new(get(self.0.as_ptr())).map(|format| MediaFormat::from_ptr(format)) }
    }

    /// Makes a key frame of the next picture that the encoder starts with.
    pub(super) fn request_key_frame(&self) -> Result<(), DeviceError> {
        let mut parameters = MediaFormat::new();
        parameters.set_i32("request-sync", 0);
        // SAFETY: the codec is alive, and copies the parameters.
        check(unsafe { AMediaCodec_setParameters(self.0.as_ptr(), parameters.as_ptr()) })
    }
}

impl Drop for MediaCodec {
    fn drop(&mut self) {
        // SAFETY: nothing else has the pointer. The buffers borrow the codec.
        // Deleting cannot fail.
        unsafe { AMediaCodec_delete(self.0.as_ptr()) };
    }
}

type GetInputFormat = unsafe extern "C" fn(*mut AMediaCodec) -> *mut AMediaFormat;

/// `AMediaCodec_getInputFormat`, which came with Android 9. An app that links to
/// it does not start on Android 8.
fn get_input_format() -> Option<GetInputFormat> {
    static FOUND: OnceLock<Option<GetInputFormat>> = OnceLock::new();
    *FOUND.get_or_init(|| {
        // SAFETY: the names end with a zero. The library is loaded already, and
        // never closed. The function has this type.
        unsafe {
            let library = libc::dlopen(c"libmediandk.so".as_ptr(), libc::RTLD_NOW);
            if library.is_null() {
                return None;
            }
            let function = libc::dlsym(library, c"AMediaCodec_getInputFormat".as_ptr());
            (!function.is_null())
                .then(|| std::mem::transmute::<*mut libc::c_void, GetInputFormat>(function))
        }
    })
}

/// A buffer for the codec to read, which it gets back with [`Self::queue`].
pub(super) struct Input<'a> {
    codec: &'a MediaCodec,
    index: usize,
}

/// How an [`Input`] was filled.
pub(super) struct Filled {
    pub(super) size: usize,
    /// In microseconds. The output gets it.
    pub(super) time: u64,
}

impl Input<'_> {
    pub(super) fn buffer(&mut self) -> Result<&mut [u8], DeviceError> {
        let mut size = 0;
        // SAFETY: the codec is alive.
        let start =
            unsafe { AMediaCodec_getInputBuffer(self.codec.0.as_ptr(), self.index, &raw mut size) };
        if start.is_null() {
            return Err(crate::failure("MediaCodec has no buffer"));
        }
        // SAFETY: the memory is mapped, so it has some content. It is ours until
        // the buffer is queued, which consumes `self`.
        Ok(unsafe { slice::from_raw_parts_mut(start, size) })
    }

    pub(super) fn queue(self, filled: &Filled) -> Result<(), DeviceError> {
        self.send(filled, 0)
    }

    /// Says that no more inputs follow.
    pub(super) fn queue_end(self, time: u64) -> Result<(), DeviceError> {
        let nothing = Filled { size: 0, time };
        self.send(&nothing, AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM)
    }

    fn send(self, filled: &Filled, flags: u32) -> Result<(), DeviceError> {
        // SAFETY: the codec is alive, and the buffer is ours to give.
        check(unsafe {
            AMediaCodec_queueInputBuffer(
                self.codec.0.as_ptr(),
                self.index,
                0,
                filled.size,
                filled.time,
                flags,
            )
        })
    }
}

pub(super) enum Answer<'a> {
    Nothing,
    NewFormat,
    Output(Output<'a>),
}

/// A buffer that the codec has filled. It goes back when this is dropped.
pub(super) struct Output<'a> {
    codec: &'a MediaCodec,
    index: usize,
    info: AMediaCodecBufferInfo,
}

impl Output<'_> {
    pub(super) const fn codec(&self) -> &MediaCodec {
        self.codec
    }

    /// Whether there is nothing in it, as in the one that only marks the end.
    pub(super) const fn is_empty(&self) -> bool {
        self.info.size <= 0
    }

    pub(super) fn data(&self) -> Result<&[u8], DeviceError> {
        let mut capacity = 0;
        // SAFETY: the codec is alive.
        let start = unsafe {
            AMediaCodec_getOutputBuffer(self.codec.0.as_ptr(), self.index, &raw mut capacity)
        };
        if start.is_null() {
            return Err(crate::failure("MediaCodec has no buffer"));
        }
        // The address has the offset of `info` in it already. Before Android 16,
        // `capacity` is more than what was written.
        let size = usize::try_from(self.info.size).unwrap_or(0).min(capacity);
        // SAFETY: the codec leaves the memory alone until the buffer goes back.
        Ok(unsafe { slice::from_raw_parts(start, size) })
    }

    /// In microseconds, as the input had it.
    pub(super) fn time(&self) -> u64 {
        u64::try_from(self.info.presentationTimeUs).unwrap_or(0)
    }

    const fn has(&self, flag: u32) -> bool {
        self.info.flags & flag != 0
    }

    pub(super) const fn is_key_frame(&self) -> bool {
        self.has(AMEDIACODEC_BUFFER_FLAG_KEY_FRAME)
    }

    /// Whether these are the headers of the stream, and not a part of it.
    pub(super) const fn is_header(&self) -> bool {
        self.has(AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG)
    }

    pub(super) const fn is_last(&self) -> bool {
        self.has(AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM)
    }

    /// Draws the picture to the window, with a time for it.
    pub(super) fn draw(self, time: Duration) -> Result<(), DeviceError> {
        let nanos = i64::try_from(time.as_nanos()).unwrap_or(i64::MAX);
        let this = std::mem::ManuallyDrop::new(self);
        // SAFETY: the codec is alive, and the buffer goes back only here.
        check(unsafe {
            AMediaCodec_releaseOutputBufferAtTime(this.codec.0.as_ptr(), this.index, nanos)
        })
    }
}

impl Drop for Output<'_> {
    fn drop(&mut self) {
        // It fails only when the codec has failed, as the next call will tell.
        // SAFETY: the codec is alive, and the buffer goes back only here.
        let _ =
            unsafe { AMediaCodec_releaseOutputBuffer(self.codec.0.as_ptr(), self.index, false) };
    }
}
