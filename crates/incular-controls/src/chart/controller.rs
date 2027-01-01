use incular_core::reactivity::ReactiveCell;
use std::{collections::BTreeSet, rc::Rc};

/// The point the user is looking at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Highlight {
    pub(super) x: f64,
    /// The chart the user is in, among those that share the controller. 0 when
    /// the application chose the place.
    pub(super) chart: usize,
    /// A series of that chart and one of its points.
    pub(super) point: Option<(usize, usize)>,
    /// Whether that series matters to the user, because they chose it or a
    /// click would choose it. The chart then marks its point.
    pub(super) picked: bool,
    /// Whether it was reached without a pointer, so that it stays when the
    /// pointer leaves and screen readers say what it shows.
    pub(super) keyboard: bool,
}

struct State {
    highlight: ReactiveCell<Option<Highlight>>,
    hidden: ReactiveCell<BTreeSet<Rc<str>>>,
}

/// The state of a [`Chart`](super::Chart): the value the user is looking at
/// and the series they have hidden.
///
/// A chart makes its own. Pass one with
/// [`Chart::controller`](super::Chart::controller) to read or change this
/// state. Charts that share a controller show the same `x` and hide the same
/// series, by name. Clones share the state.
///
/// Reading [`highlighted`](Self::highlighted) or
/// [`is_visible`](Self::is_visible) in a builder rebuilds it when the value
/// changes.
#[derive(Clone)]
pub struct ChartController(Rc<State>);

impl Default for ChartController {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for ChartController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChartController")
            .field("highlight", &*self.0.highlight.borrow())
            .field("hidden", &*self.0.hidden.borrow())
            .finish()
    }
}

impl PartialEq for ChartController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl ChartController {
    #[must_use]
    pub fn new() -> Self {
        Self(Rc::new(State {
            highlight: ReactiveCell::new(None),
            hidden: ReactiveCell::new(BTreeSet::new()),
        }))
    }

    /// The `x` the pointer or the keyboard is on, or the one given to
    /// [`highlight`](Self::highlight). A chart shows the data nearest to it,
    /// and nothing while it is outside the chart's axis.
    #[must_use]
    pub fn highlighted(&self) -> Option<f64> {
        self.reading().map(|highlight| highlight.x)
    }

    /// Shows the values at the data nearest to `x`, or none.
    pub fn highlight(&self, x: Option<f64>) {
        self.set_highlight(x.filter(|x| x.is_finite()).map(|x| Highlight {
            x,
            chart: 0,
            point: None,
            picked: false,
            keyboard: false,
        }));
    }

    #[must_use]
    pub fn is_visible(&self, series: &str) -> bool {
        self.0.hidden.source().track();
        !self.0.hidden.borrow().contains(series)
    }

    /// Shows or hides the series with this name, as the legend does.
    pub fn set_visible(&self, series: &str, visible: bool) {
        let changed = if visible {
            self.0.hidden.borrow_mut().remove(series)
        } else {
            self.0.hidden.borrow_mut().insert(series.into())
        };
        if changed {
            self.0.hidden.source().notify();
        }
    }

    pub(super) fn hidden(&self) -> BTreeSet<Rc<str>> {
        self.0.hidden.source().track();
        self.0.hidden.borrow().clone()
    }

    pub(super) fn reading(&self) -> Option<Highlight> {
        self.0.highlight.source().track();
        self.current()
    }

    pub(super) fn current(&self) -> Option<Highlight> {
        *self.0.highlight.borrow()
    }

    pub(super) fn set_highlight(&self, highlight: Option<Highlight>) {
        if self.current() != highlight {
            *self.0.highlight.borrow_mut() = highlight;
            self.0.highlight.source().notify();
        }
    }
}
