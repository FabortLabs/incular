//! Keeps buffers moving in and out of a codec, whatever is in them.

use super::codec::{Answer, Filled, MediaCodec, Output};
use incular_platform::device::DeviceError;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// How long to wait for one side of the codec while the other has work too.
const BRIEFLY: Duration = Duration::from_millis(5);

/// A codec that does nothing for so long has hung.
pub(super) const LIMIT: Duration = Duration::from_secs(5);

/// What to do with the outputs of a codec.
pub(super) trait Collect {
    fn collect(&mut self, output: Output<'_>) -> Result<(), DeviceError>;

    /// The outputs that follow have another format.
    fn format_changed(&mut self, _codec: &MediaCodec) {}

    /// Whether nobody wants more of them.
    fn is_abandoned(&self) -> bool;
}

pub(super) struct Runner<C> {
    // Goes first: it draws to a surface that the other may have.
    pub(super) codec: MediaCodec,
    pub(super) collector: C,
    /// When something last went in or came out.
    active: Instant,
    /// Of the last input.
    time: u64,
    is_over: bool,
}

impl<C: Collect> Runner<C> {
    pub(super) fn new(codec: MediaCodec, collector: C) -> Self {
        Self {
            codec,
            collector,
            active: Instant::now(),
            time: 0,
            is_over: false,
        }
    }

    /// Waits for an empty buffer, lets `fill` write to it, and collects what is
    /// ready.
    pub(super) fn feed(
        &mut self,
        fill: impl FnOnce(&mut C, &MediaCodec, &mut [u8]) -> Result<Filled, DeviceError>,
    ) -> Result<(), DeviceError> {
        self.active = Instant::now();
        loop {
            self.drain(Duration::ZERO)?;
            if let Some(mut input) = self.codec.input(BRIEFLY)? {
                let filled = fill(&mut self.collector, &self.codec, input.buffer()?)?;
                self.time = filled.time;
                input.queue(&filled)?;
                break;
            }
            self.check()?;
        }
        self.active = Instant::now();
        self.drain(Duration::ZERO)
    }

    /// Collects the outputs that there are. Waits for the first, but not longer
    /// than `patience`.
    pub(super) fn drain(&mut self, patience: Duration) -> Result<(), DeviceError> {
        while !self.is_over {
            match self.codec.output(patience)? {
                Answer::Nothing => break,
                Answer::NewFormat => self.collector.format_changed(&self.codec),
                Answer::Output(output) => {
                    self.is_over = output.is_last();
                    if !output.is_empty() {
                        self.collector.collect(output)?;
                    }
                    self.active = Instant::now();
                }
            }
        }
        Ok(())
    }

    /// Collects everything that is still to come.
    pub(super) fn finish(&mut self) -> Result<(), DeviceError> {
        self.active = Instant::now();
        loop {
            self.drain(Duration::ZERO)?;
            if let Some(input) = self.codec.input(BRIEFLY)? {
                input.queue_end(self.time)?;
                break;
            }
            self.check()?;
        }
        while !self.is_over {
            self.drain(4 * BRIEFLY)?;
            self.check()?;
        }
        Ok(())
    }

    /// Collects what is ready, and says how soon to look again: soon after
    /// something happened and then ever later, so that a late output waits only
    /// a little longer and a pause costs nothing.
    pub(super) fn poll(&mut self) -> Result<Option<Duration>, DeviceError> {
        self.drain(Duration::ZERO)?;
        let quiet = self.active.elapsed();
        let soon = (quiet / 4).clamp(Duration::from_millis(1), Duration::from_millis(250));
        Ok((quiet < 2 * LIMIT).then_some(soon))
    }

    fn check(&self) -> Result<(), DeviceError> {
        if self.collector.is_abandoned() {
            Err(DeviceError::Stopped)
        } else if self.active.elapsed() > LIMIT {
            Err(crate::failure("MediaCodec does not answer"))
        } else {
            Ok(())
        }
    }
}

/// What went in and has not come out yet, with its exact time: codecs count in
/// microseconds.
pub(super) struct Travelers<T>(VecDeque<(u64, Duration, T)>);

impl<T> Travelers<T> {
    /// More than any codec holds on to. Those that it lost are forgotten then.
    const MOST: usize = 64;

    pub(super) const fn new() -> Self {
        Self(VecDeque::new())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The time to give the codec.
    pub(super) fn add(&mut self, time: Duration, what: T) -> u64 {
        let micros = u64::try_from(time.as_micros()).unwrap_or(u64::MAX >> 1);
        self.add_at(micros, time, what);
        micros
    }

    /// The same for encoders, which want times that grow.
    pub(super) fn add_later(&mut self, time: Duration, what: T, last: Option<u64>) -> u64 {
        let least = last.map_or(0, |last| last + 1);
        let micros = u64::try_from(time.as_micros()).unwrap_or(u64::MAX >> 1);
        let micros = micros.max(least);
        self.add_at(micros, time, what);
        micros
    }

    fn add_at(&mut self, micros: u64, time: Duration, what: T) {
        if self.0.len() == Self::MOST {
            self.0.pop_front();
        }
        self.0.push_back((micros, time, what));
    }

    /// The one that the codec has given this time back for.
    pub(super) fn take(&mut self, micros: u64) -> Option<(Duration, T)> {
        let index = self.0.iter().position(|(known, ..)| *known == micros)?;
        self.0.remove(index).map(|(_, time, what)| (time, what))
    }

    pub(super) fn take_first(&mut self) -> Option<(Duration, T)> {
        self.0.pop_front().map(|(_, time, what)| (time, what))
    }
}
