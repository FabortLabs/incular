//! `AudioConverter`, which has Apple's codecs for sound.

use super::{Status, check};
use crate::AudioCodec;
use incular_platform::device::DeviceError;
use objc2_audio_toolbox::{
    AudioConverterDispose, AudioConverterFillComplexBuffer, AudioConverterGetProperty,
    AudioConverterGetPropertyInfo, AudioConverterNew, AudioConverterPropertyID, AudioConverterRef,
    AudioConverterSetProperty, AudioFormatGetProperty, AudioFormatGetPropertyInfo,
    AudioFormatPropertyID, kAudioConverterErr_FormatNotSupported,
    kAudioFormatProperty_DecodeFormatIDs, kAudioFormatProperty_EncodeFormatIDs,
    kAudioFormatProperty_FormatInfo,
};
use objc2_core_audio_types::{
    AudioBuffer, AudioBufferList, AudioFormatID, AudioStreamBasicDescription,
    AudioStreamPacketDescription, kAudioFormatFLAC, kAudioFormatFlagsNativeFloatPacked,
    kAudioFormatLinearPCM, kAudioFormatMPEG4AAC, kAudioFormatMPEGLayer3, kAudioFormatOpus,
};
use std::{
    ffi::c_void,
    ptr::{NonNull, null, null_mut},
    time::Duration,
};

/// What the callback answers when there is no sound for now. Apple's own
/// numbers are four letters, or negative.
const HUNGRY: Status = 1;

pub(super) const fn format_id(codec: AudioCodec) -> AudioFormatID {
    match codec {
        AudioCodec::Aac => kAudioFormatMPEG4AAC,
        AudioCodec::Opus => kAudioFormatOpus,
        AudioCodec::Mp3 => kAudioFormatMPEGLayer3,
        AudioCodec::Flac => kAudioFormatFLAC,
    }
}

pub(super) fn can_decode(codec: AudioCodec) -> bool {
    formats(kAudioFormatProperty_DecodeFormatIDs).contains(&format_id(codec))
}

/// Only what [`encode_audio`](crate::encode_audio) offers.
pub(super) fn can_encode(codec: AudioCodec) -> bool {
    matches!(codec, AudioCodec::Aac | AudioCodec::Opus)
        && formats(kAudioFormatProperty_EncodeFormatIDs).contains(&format_id(codec))
}

fn formats(list: AudioFormatPropertyID) -> Vec<AudioFormatID> {
    let mut bytes = 0;
    // SAFETY: the list needs no specifier, and `bytes` is a local.
    let status = unsafe { AudioFormatGetPropertyInfo(list, 0, null(), NonNull::from(&mut bytes)) };
    if status != 0 {
        return Vec::new();
    }
    let mut formats = vec![0; bytes as usize / size_of::<AudioFormatID>()];
    // SAFETY: there is room for as many bytes as are asked for.
    let status = unsafe {
        AudioFormatGetProperty(list, 0, null(), &raw mut bytes, formats.as_mut_ptr().cast())
    };
    if status == 0 { formats } else { Vec::new() }
}

/// Samples as this crate has them.
pub(super) fn samples_format(sample_rate: f64, channels: u32) -> AudioStreamBasicDescription {
    let bytes = channels * size_of::<f32>() as u32;
    AudioStreamBasicDescription {
        mSampleRate: sample_rate,
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagsNativeFloatPacked,
        mBytesPerPacket: bytes,
        mFramesPerPacket: 1,
        mBytesPerFrame: bytes,
        mChannelsPerFrame: channels,
        mBitsPerChannel: 32,
        mReserved: 0,
    }
}

/// `packet_length` is in samples of each channel.
pub(super) fn packet_format(
    codec: AudioCodec,
    sample_rate: u32,
    channels: u16,
    packet_length: u32,
) -> AudioStreamBasicDescription {
    AudioStreamBasicDescription {
        mSampleRate: sample_rate.into(),
        mFormatID: format_id(codec),
        mFormatFlags: 0,
        // It varies.
        mBytesPerPacket: 0,
        mFramesPerPacket: packet_length,
        mBytesPerFrame: 0,
        mChannelsPerFrame: channels.into(),
        mBitsPerChannel: 0,
        mReserved: 0,
    }
}

/// What the system reads from the headers of a stream. HE-AAC has more samples
/// than its headers say at first sight, for example.
pub(super) fn described_by(
    cookie: &[u8],
    guess: AudioStreamBasicDescription,
) -> AudioStreamBasicDescription {
    let mut format = guess;
    let mut size = size_of::<AudioStreamBasicDescription>() as u32;
    // SAFETY: the cookie is as long as is said, and there is room for a format.
    let status = unsafe {
        AudioFormatGetProperty(
            kAudioFormatProperty_FormatInfo,
            cookie.len() as u32,
            cookie.as_ptr().cast(),
            &raw mut size,
            (&raw mut format).cast(),
        )
    };
    let is_whole = status == 0 && format.mSampleRate > 0. && format.mChannelsPerFrame > 0;
    if is_whole { format } else { guess }
}

/// Sound on its way into a converter.
pub(super) struct Feed<'a> {
    pub(super) bytes: &'a [u8],
    /// How many packets `bytes` are. A moment of samples counts as one.
    pub(super) packets: u32,
    /// Nothing follows, so what the codec holds back may come out.
    pub(super) is_last: bool,
}

/// What the callback gets.
struct Table<'a> {
    feed: Feed<'a>,
    channels: u32,
    /// The converter reads it after the callback returned.
    description: AudioStreamPacketDescription,
}

pub(super) struct Converter {
    converter: AudioConverterRef,
    /// What goes in has so many.
    channels: u32,
}

impl Drop for Converter {
    fn drop(&mut self) {
        // SAFETY: it was made in `new`, and goes with this.
        unsafe { AudioConverterDispose(self.converter) };
    }
}

impl Converter {
    pub(super) fn new(
        mut from: AudioStreamBasicDescription,
        mut to: AudioStreamBasicDescription,
    ) -> Result<Self, DeviceError> {
        let mut converter = null_mut();
        // SAFETY: all are locals, which the call reads or writes.
        let status = unsafe {
            AudioConverterNew(
                NonNull::from(&mut from),
                NonNull::from(&mut to),
                NonNull::from(&mut converter),
            )
        };
        if status == kAudioConverterErr_FormatNotSupported {
            return Err(DeviceError::Unsupported);
        }
        check(status, "the sound codec did not start")?;
        Ok(Self {
            converter,
            channels: from.mChannelsPerFrame,
        })
    }

    /// Whether the converter took the property.
    pub(super) fn set<T>(&self, property: AudioConverterPropertyID, value: &[T]) -> bool {
        // SAFETY: the value is as long as is said.
        let status = unsafe {
            AudioConverterSetProperty(
                self.converter,
                property,
                size_of_val(value) as u32,
                NonNull::from(value).cast(),
            )
        };
        status == 0
    }

    /// All values of a property, or none.
    pub(super) fn get<T: Copy + Default>(&self, property: AudioConverterPropertyID) -> Vec<T> {
        let mut bytes = 0;
        // SAFETY: it writes a local.
        let status = unsafe {
            AudioConverterGetPropertyInfo(self.converter, property, &raw mut bytes, null_mut())
        };
        if status != 0 {
            return Vec::new();
        }
        let mut values = vec![T::default(); bytes as usize / size_of::<T>()];
        // SAFETY: there is room for as many bytes as are asked for, and the
        // callers name the type of the property.
        let status = unsafe {
            AudioConverterGetProperty(
                self.converter,
                property,
                NonNull::from(&mut bytes),
                NonNull::from(&mut values[..]).cast(),
            )
        };
        if status == 0 { values } else { Vec::new() }
    }

    /// Converts all of `feed`. `room` holds `packets` of the output's packets,
    /// and `each` gets what was written there, piece by piece.
    pub(super) fn run<T: Copy>(
        &mut self,
        feed: Feed<'_>,
        room: &mut [T],
        packets: u32,
        mut each: impl FnMut(&[T]),
    ) -> Result<(), DeviceError> {
        let mut table = Table {
            feed,
            channels: self.channels,
            description: NO_DESCRIPTION,
        };
        loop {
            let mut count = packets;
            let mut list = AudioBufferList {
                mNumberBuffers: 1,
                mBuffers: [AudioBuffer {
                    mNumberChannels: self.channels,
                    mDataByteSize: size_of_val(room) as u32,
                    mData: room.as_mut_ptr().cast(),
                }],
            };
            let mut description = NO_DESCRIPTION;
            // Only compressed packets have one, which are made one by one.
            let descriptions = if packets == 1 {
                &raw mut description
            } else {
                null_mut()
            };
            // SAFETY: `supply` gets the table, which outlives the call. The
            // room is as long as is said, and any bytes make a `T`: callers
            // have samples or bytes. The converter reads `feed` only until it
            // asks for more, which the last call here waits for.
            let status = unsafe {
                AudioConverterFillComplexBuffer(
                    self.converter,
                    Some(supply),
                    (&raw mut table).cast(),
                    NonNull::from(&mut count),
                    NonNull::from(&mut list),
                    descriptions,
                )
            };
            if status != HUNGRY {
                check(status, "the sound cannot be converted")?;
            }
            if count > 0 {
                let length = list.mBuffers[0].mDataByteSize as usize / size_of::<T>();
                each(&room[..length.min(room.len())]);
            }
            if status == HUNGRY || count == 0 {
                return Ok(());
            }
        }
    }
}

const NO_DESCRIPTION: AudioStreamPacketDescription = AudioStreamPacketDescription {
    mStartOffset: 0,
    mVariableFramesInPacket: 0,
    mDataByteSize: 0,
};

/// Gives the converter the whole feed at once, and then nothing.
///
/// # Safety
///
/// `table` is a [`Table`], and the other pointers are the converter's.
unsafe extern "C-unwind" fn supply(
    _converter: AudioConverterRef,
    packets: NonNull<u32>,
    list: NonNull<AudioBufferList>,
    descriptions: *mut *mut AudioStreamPacketDescription,
    table: *mut c_void,
) -> Status {
    // SAFETY: as the caller promises. Nobody else uses them meanwhile.
    unsafe {
        let table = &mut *table.cast::<Table<'_>>();
        let count = std::mem::take(&mut table.feed.packets);
        let bytes = if count == 0 { &[] } else { table.feed.bytes };
        packets.write(count);
        table.description.mDataByteSize = bytes.len() as u32;
        if !descriptions.is_null() {
            *descriptions = &raw mut table.description;
        }
        let list = &mut *list.as_ptr();
        list.mNumberBuffers = 1;
        list.mBuffers[0] = AudioBuffer {
            mNumberChannels: table.channels,
            mDataByteSize: bytes.len() as u32,
            mData: bytes.as_ptr().cast_mut().cast(),
        };
        if count > 0 || table.feed.is_last {
            0
        } else {
            HUNGRY
        }
    }
}

/// The time so many samples of each channel after `start`.
pub(super) fn after(start: Duration, samples: u64, sample_rate: u32) -> Duration {
    let nanos = u128::from(samples) * 1_000_000_000 / u128::from(sample_rate.max(1));
    start + Duration::from_nanos(nanos as u64)
}
