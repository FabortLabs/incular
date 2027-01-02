//! Changes the rate of samples, for browsers that do not.

/// Goes on where the last call ended.
pub(crate) struct Resampler {
    /// Frames that go in for each that comes out.
    step: f64,
    channels: usize,
    /// Where the next frame lies, counted from the start of `waiting`.
    place: f64,
    waiting: Vec<f32>,
}

impl Resampler {
    pub(crate) fn new(from: f64, to: f64, channels: u16) -> Self {
        Self {
            step: from / to,
            channels: usize::from(channels),
            place: 0.,
            waiting: Vec::new(),
        }
    }

    /// Averages the frames that fall together, and draws lines between those
    /// that are pulled apart.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "places in a short buffer"
    )]
    pub(crate) fn push(&mut self, samples: &[f32]) -> Vec<f32> {
        self.waiting.extend_from_slice(samples);
        let count = self.waiting.len() / self.channels;
        let width = self.step.max(1.);
        let mut out = Vec::new();
        while self.place + width + 1. < count as f64 {
            let (first, part) = (self.place as usize, self.place.fract() as f32);
            let end = self.place + width;
            for channel in 0..self.channels {
                let at = |frame: usize| self.waiting[frame * self.channels + channel];
                out.push(if self.step > 1. {
                    // Each as much as it lies inside.
                    let inside = |frame: usize| {
                        let start = frame as f64;
                        ((start + 1.).min(end) - start.max(self.place)) as f32
                    };
                    let sum: f32 = (first..end.ceil() as usize)
                        .map(|frame| at(frame) * inside(frame))
                        .sum();
                    sum / width as f32
                } else {
                    at(first) + (at(first + 1) - at(first)) * part
                });
            }
            self.place += self.step;
        }
        let used = (self.place as usize).min(count);
        self.waiting.drain(..used * self.channels);
        self.place -= used as f64;
        out
    }
}
