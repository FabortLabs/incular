use super::data::ChartData;
use incular_core::Color;
use std::rc::Rc;

/// How a [`Series`] is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeriesKind {
    /// A line through the points.
    Line,
    /// A line with the space down to zero filled.
    Area,
    /// A bar from zero for each point.
    Bar,
    /// A mark at each point, with nothing between them.
    Scatter,
}

/// One set of points with a name.
///
/// The name shows in the legend and beside each value. It also tells the
/// chart which series is which when the data changes, so give every series of
/// a chart its own.
#[derive(Clone, Debug)]
pub struct Series {
    pub(super) name: Rc<str>,
    pub(super) kind: SeriesKind,
    pub(super) data: ChartData,
    pub(super) color: Option<Color>,
}

impl Series {
    #[must_use]
    pub fn new(kind: SeriesKind, name: impl Into<Rc<str>>, data: impl Into<ChartData>) -> Self {
        Self {
            name: name.into(),
            kind,
            data: data.into(),
            color: None,
        }
    }

    /// A line, for values that change along `x`.
    #[must_use]
    pub fn line(name: impl Into<Rc<str>>, data: impl Into<ChartData>) -> Self {
        Self::new(SeriesKind::Line, name, data)
    }

    /// A filled line, for amounts that change along `x`.
    #[must_use]
    pub fn area(name: impl Into<Rc<str>>, data: impl Into<ChartData>) -> Self {
        Self::new(SeriesKind::Area, name, data)
    }

    /// Bars, for amounts to compare.
    #[must_use]
    pub fn bar(name: impl Into<Rc<str>>, data: impl Into<ChartData>) -> Self {
        Self::new(SeriesKind::Bar, name, data)
    }

    /// Separate marks, for how two values relate.
    #[must_use]
    pub fn scatter(name: impl Into<Rc<str>>, data: impl Into<ChartData>) -> Self {
        Self::new(SeriesKind::Scatter, name, data)
    }

    /// Replaces the color that the style gives this series by its place in
    /// the chart.
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
}
