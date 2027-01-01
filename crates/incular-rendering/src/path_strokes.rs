//! Paths derived from how a stroke draws another path.

use kurbo::{Affine, BezPath, Cap, Join, Shape as _, StrokeOpts};

use crate::{FillRule, LineCap, LineJoin, Path, Stroke};

/// More dashes than this in one path are drawn as an unbroken line: they
/// come from a mistaken unit or a hostile file, not from a visible pattern.
const MAX_DASHES: f64 = 50_000.;
/// The size paths are brought to before they are measured. Kurbo measures to
/// a fixed distance, which takes it very long on large ones.
const MEASURED_SIZE: f64 = 1_000.;

impl Path {
    /// The pieces of this path that a dashed line draws. `pattern` holds the
    /// lengths of a dash, the gap after it, the next dash and so on, and
    /// `phase` is how far into the pattern the line starts. A pattern with an
    /// odd count is repeated once, as in SVG and CSS.
    ///
    /// Stroke the result. A zero length with round caps makes dots:
    ///
    /// ```
    /// use incular_core::Offset;
    /// use incular_rendering::Path;
    ///
    /// let mut line = Path::builder();
    /// line.move_to(Offset::ZERO).line_to(Offset::new(100., 0.));
    /// let dots = line.build().dashed(&[0., 8.], 0.);
    /// # assert!(dots.bez_path().elements().len() > 20);
    /// ```
    ///
    /// The path comes back unbroken when the pattern has a length that is
    /// negative or not finite, or adds up to nothing.
    #[must_use]
    pub fn dashed(&self, pattern: &[f32], phase: f32) -> Self {
        let period: f64 = pattern.iter().copied().map(f64::from).sum();
        let usable = pattern.iter().all(|length| *length >= 0.) && period.is_finite();
        if !usable || period <= 0. || !phase.is_finite() || !self.bez_path().is_finite() {
            return self.clone();
        }
        let extent = self.bez_path().control_box();
        let scale = MEASURED_SIZE / extent.width().max(extent.height()).max(MEASURED_SIZE);
        let measured = Affine::scale(scale) * self.bez_path();
        let mut lengths: Vec<f64> = pattern
            .iter()
            .map(|length| f64::from(*length) * scale)
            .collect();
        if lengths.len() % 2 == 1 {
            lengths.extend_from_within(..);
        }
        let total: f64 = lengths.iter().sum();
        let count = measured.perimeter(0.1) / total * lengths.len() as f64;
        if !count.is_finite() || count > MAX_DASHES {
            return self.clone();
        }
        // A dash of no length still has a direction, so that its caps show.
        for dash in lengths.iter_mut().step_by(2) {
            *dash = dash.max(total * 1e-4);
        }
        let pieces = kurbo::dash(measured.iter(), f64::from(phase) * scale, &lengths);
        let pieces: BezPath = pieces.collect();
        Self::from_bez_path(Affine::scale(1. / scale) * pieces)
    }

    /// The area `stroke` covers along this path, as a path to fill, clip
    /// with or combine with others.
    #[must_use]
    pub fn stroked(&self, stroke: Stroke) -> Self {
        let width = f64::from(stroke.width);
        if !(width.is_finite() && width > 0.) || !self.bez_path().is_finite() {
            return Self::default();
        }
        let style = kurbo::Stroke::new(width)
            .with_caps(match stroke.cap {
                LineCap::Butt => Cap::Butt,
                LineCap::Round => Cap::Round,
                LineCap::Square => Cap::Square,
            })
            .with_join(match stroke.join {
                LineJoin::Miter => Join::Miter,
                LineJoin::Round => Join::Round,
                LineJoin::Bevel => Join::Bevel,
            })
            .with_miter_limit(f64::from(stroke.miter_limit));
        // Relative to the width, so that the outline can be enlarged, and
        // to the size, so that a hairline around the world stays short.
        let extent = self.bez_path().control_box();
        let tolerance = (width * 2e-3)
            .max(extent.width().max(extent.height()) * 1e-6)
            .max(1e-6);
        Self::from_bez_path(kurbo::stroke(
            self.bez_path().iter(),
            &style,
            &StrokeOpts::default(),
            tolerance,
        ))
        .with_fill_rule(FillRule::NonZero)
    }
}
