//! Pieces of memory with a time, which Media Foundation calls samples.

use std::{collections::BTreeMap, time::Duration};
use windows::{
    Win32::Media::MediaFoundation::{IMFSample, MFCreateAlignedMemoryBuffer, MFCreateSample},
    core::Result,
};

/// Media Foundation counts time in steps of 100 nanoseconds.
pub(super) fn ticks(time: Duration) -> i64 {
    i64::try_from(time.as_nanos() / 100).unwrap_or(i64::MAX)
}

/// The opposite of [`ticks`], but for what was cut off.
fn time(ticks: i64) -> Duration {
    Duration::from_nanos(ticks.max(0).cast_unsigned().saturating_mul(100))
}

/// A sample with room for `length` bytes, none of them written.
/// `alignment` is a power of two, or 0 for any.
pub(super) fn empty(length: usize, alignment: u32) -> Result<IMFSample> {
    let length = u32::try_from(length.max(1)).unwrap_or(u32::MAX);
    // SAFETY: calls with live objects. The function wants the alignment less
    // one.
    unsafe {
        let buffer = MFCreateAlignedMemoryBuffer(length, alignment.saturating_sub(1))?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        Ok(sample)
    }
}

/// A sample of `length` bytes that `write` fills.
pub(super) fn filled(
    length: usize,
    alignment: u32,
    write: impl FnOnce(&mut [u8]),
) -> Result<IMFSample> {
    let sample = empty(length, alignment)?;
    // SAFETY: the buffer has room for `length` bytes, and only this function
    // uses them while it is locked.
    unsafe {
        let buffer = sample.GetBufferByIndex(0)?;
        let mut start = std::ptr::null_mut();
        buffer.Lock(&raw mut start, None, None)?;
        if !start.is_null() {
            write(std::slice::from_raw_parts_mut(start, length));
        }
        buffer.Unlock()?;
        buffer.SetCurrentLength(u32::try_from(length).unwrap_or(u32::MAX))?;
    }
    Ok(sample)
}

/// Shows the bytes of a sample to `read`.
pub(super) fn read<T>(sample: &IMFSample, read: impl FnOnce(&[u8]) -> T) -> Result<T> {
    // SAFETY: the buffer has as many bytes as it says, and they are read while
    // it is locked.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut start, mut length) = (std::ptr::null_mut(), 0);
        buffer.Lock(&raw mut start, None, Some(&raw mut length))?;
        let bytes = if start.is_null() {
            &[]
        } else {
            std::slice::from_raw_parts(start, length as usize)
        };
        let answer = read(bytes);
        buffer.Unlock()?;
        Ok(answer)
    }
}

/// The exact times of the inputs, which outputs get back.
#[derive(Default)]
pub(super) struct Times(BTreeMap<i64, Duration>);

impl Times {
    /// Notes the time of an input, and gives it to its sample. Some transforms
    /// make up a time for a sample that lasts no time or that does not say.
    pub(super) fn stamp(
        &mut self,
        sample: &IMFSample,
        time: Duration,
        duration: Duration,
    ) -> Result<()> {
        let ticks = ticks(time);
        self.0.insert(ticks, time);
        // SAFETY: plain setters.
        unsafe {
            sample.SetSampleTime(ticks)?;
            sample.SetSampleDuration(self::ticks(duration).max(1))
        }
    }

    /// The time of an output whose sample says `ticks`. Outputs come in the
    /// order of time, so no earlier one follows.
    pub(super) fn find(&mut self, ticks: Option<i64>) -> Duration {
        let Some(ticks) = ticks else {
            return self.0.pop_first().map_or(Duration::ZERO, |(_, time)| time);
        };
        self.0 = self.0.split_off(&ticks);
        self.0.get(&ticks).copied().unwrap_or_else(|| time(ticks))
    }
}
