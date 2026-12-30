//! Webcams offer many sizes, rates and formats, and rarely the exact one that
//! the app wants.

use crate::CameraOptions;
use incular_platform::PhysicalSize;

/// One way in which a camera can film.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mode<F> {
    pub(crate) size: PhysicalSize,
    /// Frames a second, at most.
    pub(crate) frame_rate: f32,
    /// Its frames have to be decoded on the CPU first.
    pub(crate) is_compressed: bool,
    pub(crate) format: F,
}

/// The mode that comes closest to `options`: a doubled or halved picture counts
/// as much as two thirds of the frames, and whatever needs no decoding wins a tie.
pub(crate) fn closest<F>(
    modes: impl IntoIterator<Item = Mode<F>>,
    options: &CameraOptions,
) -> Option<Mode<F>> {
    #[expect(clippy::cast_precision_loss, reason = "only compared")]
    let area = |size: PhysicalSize| size.width.max(1) as f32 * size.height.max(1) as f32;
    let shape = |size: PhysicalSize| {
        (area(PhysicalSize::new(size.width, 1)) / area(PhysicalSize::new(size.height, 1))).log2()
    };
    #[expect(clippy::cast_precision_loss, reason = "only compared")]
    let wanted_rate = options.frame_rate as f32;
    let distance = |mode: &Mode<F>| {
        let size = (area(mode.size) / area(options.size)).log2().abs();
        let shape = (shape(mode.size) - shape(options.size)).abs();
        // One frame in ten less is not worth another size: 29.97 is 30.
        let missing = (wanted_rate / mode.frame_rate.max(0.1)).log2();
        let missing = if missing < 0.16 { 0. } else { missing };
        size + shape + missing * 1.7 + if mode.is_compressed { 0.1 } else { 0. }
    };
    modes
        .into_iter()
        .map(|mode| (distance(&mode), mode))
        .min_by(|(one, _), (other, _)| one.total_cmp(other))
        .map(|(_, mode)| mode)
}
