//! Line, area, bar and scatter charts.
//!
//! A [`Chart`] draws any mix of [`Series`] over one pair of axes. It picks the
//! ticks, names the series in a legend, shows the values under the pointer
//! and animates from old data to new:
//!
//! ```
//! use incular_controls::chart::{Chart, ChartAxis, Series};
//!
//! fn sales() -> Chart {
//!     Chart::new([
//!         Series::bar("Sales", [120, 180, 150]),
//!         Series::line("Goal", [100, 140, 180]),
//!     ])
//!     .x_axis(ChartAxis::categories(["May", "June", "July"]))
//!     .y_axis(ChartAxis::new().title("Orders"))
//!     .semantic_label("Orders by month")
//! }
//! ```
//!
//! Points are `y` values, which count up from 0 along `x`, or `(x, y)` pairs.
//! `None` leaves a gap.
//!
//! # Many points
//!
//! Drawing a chart takes about as long for a million points as for a few
//! thousand, because it follows the pixels and not the points. Collect the
//! points into a [`ChartData`] once and pass clones of it, so that a rebuild
//! does not copy them. To let the user look closer, give the horizontal
//! [`ChartAxis`] a [`min`](ChartAxis::min) and a [`max`](ChartAxis::max): the
//! vertical axis follows the points in between.
//!
//! # Input
//!
//! | Input | Effect |
//! | --- | --- |
//! | Pointer over the chart, touch | Show the values there |
//! | Left, Right | Go to the next point |
//! | Page Up, Page Down | Go a tenth of the axis |
//! | Home, End | First, last point |
//! | Up, Down | Go to another series |
//! | Escape | Hide the values |
//! | Click, Enter, Space | Run [`Chart::on_select`] |
//! | Click or Space on a name in the legend | Hide or show the series |
//!
//! Screen readers get the chart as one image that says its label and, after
//! the increase and decrease gestures or the keys above, the values of a
//! point.

mod axis;
mod controller;
mod data;
mod input;
mod layout;
mod legend;
mod paint;
mod reading;
mod readout;
mod series;
mod style;

pub use axis::ChartAxis;
pub use controller::ChartController;
pub use data::{ChartData, ChartNumber, ChartValue};
pub use reading::ChartHit;
pub use series::{Series, SeriesKind};
pub use style::ChartStyle;

use incular_config::{Constraints, TextDirection};
use incular_core::{Size, reactivity::ReactiveCell};
use incular_semantics::SemanticRole;
use incular_text::TextScaler;
use incular_widgets::{
    AnimationController, Builder, Column, CrossAxisAlignment, CustomPaint, Directionality,
    Expanded, Focus, FocusNode, FocusTraversalGroup, LayoutBuilder, MediaQuery, Semantics,
    SizedBox, Stack, Widget,
};
use layout::{Plot, Source, Stacks};
use paint::{PlotPainter, ReadingPainter, Transition};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

/// The size a chart takes along a direction without a limit.
const UNBOUNDED: Size = Size {
    width: 400.0,
    height: 240.0,
};

/// Where a [`Chart`] names its series.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LegendPlacement {
    #[default]
    Top,
    Bottom,
    /// Nowhere. Say in another way which series is which.
    None,
}

type SelectCallback = Rc<dyn Fn(&ChartHit)>;

/// A chart. See the [module](self) for an example and the keyboard shortcuts.
///
/// It fills the space it is given, and takes 400 by 240 where there is no
/// limit.
#[derive(Clone)]
pub struct Chart {
    series: Rc<[Series]>,
    axes: Rc<[ChartAxis; 2]>,
    stacked: bool,
    legend: LegendPlacement,
    animation: Duration,
    controller: Option<ChartController>,
    label: Option<Rc<str>>,
    style: Option<Rc<ChartStyle>>,
    on_select: Option<SelectCallback>,
}

impl Chart {
    #[must_use]
    pub fn new(series: impl IntoIterator<Item = Series>) -> Self {
        Self {
            series: series.into_iter().collect(),
            axes: Rc::default(),
            stacked: false,
            legend: LegendPlacement::default(),
            animation: Duration::from_millis(300),
            controller: None,
            label: None,
            style: None,
            on_select: None,
        }
    }

    /// Describes the horizontal axis.
    #[must_use]
    pub fn x_axis(mut self, axis: ChartAxis) -> Self {
        Rc::make_mut(&mut self.axes)[0] = axis;
        self
    }

    /// Describes the vertical axis.
    #[must_use]
    pub fn y_axis(mut self, axis: ChartAxis) -> Self {
        Rc::make_mut(&mut self.axes)[1] = axis;
        self
    }

    /// Puts bars on top of bars and areas on top of areas, to show what they
    /// add up to. Otherwise bars stand side by side and areas overlap.
    #[must_use]
    pub fn stacked(mut self, stacked: bool) -> Self {
        self.stacked = stacked;
        self
    }

    /// Where the legend goes. A chart with one series never has one, so name
    /// that series above the chart.
    #[must_use]
    pub fn legend(mut self, placement: LegendPlacement) -> Self {
        self.legend = placement;
        self
    }

    /// How long the chart takes to grow and to move to new data. It takes no
    /// time where the system asks for less motion.
    #[must_use]
    pub fn animation(mut self, duration: Duration) -> Self {
        self.animation = duration;
        self
    }

    /// Shares the chart's state with the application and with other charts.
    #[must_use]
    pub fn controller(mut self, controller: ChartController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Names the chart for screen readers. Without it they say the names of
    /// the series.
    #[must_use]
    pub fn semantic_label(mut self, label: impl Into<Rc<str>>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Replaces the colors, text styles and sizes of the theme.
    #[must_use]
    pub fn style(mut self, style: ChartStyle) -> Self {
        self.style = Some(Rc::new(style));
        self
    }

    /// Runs when the user chooses a point, with a click or with Enter.
    #[must_use]
    pub fn on_select(mut self, callback: impl Fn(&ChartHit) + 'static) -> Self {
        self.on_select = Some(Rc::new(callback));
        self
    }
}

/// What a mounted chart keeps between builds.
struct Mounted {
    /// The state of a chart that was given no controller.
    own: ChartController,
    live: Rc<Live>,
}

struct Live {
    focus: FocusNode,
    focused: ReactiveCell<bool>,
    progress: AnimationController,
    /// The plot on screen, or the one it is changing into.
    plot: RefCell<Option<Rc<Plot>>>,
    /// The plot it is changing from.
    from: Rc<RefCell<Option<Rc<Plot>>>>,
    /// The stacks of the plot on screen.
    stacks: RefCell<Vec<Stacks>>,
    /// Whether the keyboard is in use, so that the focus has to be seen.
    by_key: Cell<bool>,
    /// The pointer that is down, and where it went down.
    press: Cell<Option<input::Press>>,
    /// Whether a pointer has asked for the focus that is about to come.
    pointed: Cell<bool>,
}

impl Live {
    /// A number that no other mounted chart has.
    fn id(&self) -> usize {
        std::ptr::from_ref(self).addr()
    }

    /// Takes over from the plot on screen, and starts to move there if the
    /// data is different.
    fn show(&self, plot: Rc<Plot>, duration: Duration) -> Transition {
        let previous = self.plot.replace(Some(plot.clone()));
        if !previous
            .as_ref()
            .is_some_and(|previous| previous.shows_same(&plot))
        {
            let from = previous.map(|previous| self.transition().now(&previous));
            self.from.replace(from);
            if duration.is_zero() {
                self.progress.set_value(1.0);
            } else {
                self.progress.set_duration(duration);
                self.progress.forward_from_on_next_tick(0.0);
            }
        }
        self.transition()
    }

    fn transition(&self) -> Transition {
        Transition {
            from: self.from.clone(),
            progress: self.progress.clone(),
        }
    }
}

impl From<Chart> for Widget {
    fn from(chart: Chart) -> Self {
        Self::with_mounted_value(
            || Mounted {
                own: ChartController::new(),
                live: Rc::new(Live {
                    focus: FocusNode::new(),
                    focused: ReactiveCell::new(false),
                    progress: AnimationController::new(Duration::ZERO).with_vsync(),
                    plot: RefCell::default(),
                    from: Rc::default(),
                    stacks: RefCell::default(),
                    by_key: Cell::new(false),
                    press: Cell::new(None),
                    pointed: Cell::new(false),
                }),
            },
            move |mounted, context| {
                let theme = crate::current_control_theme(context);
                let still = context.disable_animations() || theme.motion.reduced_motion;
                let view = Rc::new(View {
                    controller: chart.controller.as_ref().unwrap_or(&mounted.own).clone(),
                    live: mounted.live.clone(),
                    style: chart
                        .style
                        .clone()
                        .unwrap_or_else(|| Rc::new(ChartStyle::from_theme(&theme))),
                    animation: if still {
                        Duration::ZERO
                    } else {
                        chart.animation
                    },
                    scaler: MediaQuery::text_scaler_of(context),
                    direction: Directionality::maybe_of(context).unwrap_or(TextDirection::Ltr),
                    chart: chart.clone(),
                });
                view.build()
            },
        )
    }
}

/// A chart with everything it takes from where it stands.
struct View {
    chart: Chart,
    controller: ChartController,
    live: Rc<Live>,
    style: Rc<ChartStyle>,
    animation: Duration,
    scaler: TextScaler,
    direction: TextDirection,
}

impl View {
    fn build(self: Rc<Self>) -> Widget {
        let placement = self.chart.legend;
        let legend = (placement != LegendPlacement::None && self.chart.series.len() > 1)
            .then(|| legend::legend(&self.chart.series, &self.controller, &self.style));
        LayoutBuilder::new(move |_, constraints| {
            let size = bounded(constraints);
            let view = self.clone();
            let plot: Widget =
                LayoutBuilder::new(move |_, constraints| view.plot(bounded(constraints))).into();
            let content = match &legend {
                None => plot,
                Some(legend) => {
                    let gap: Widget = SizedBox::new().height(8.0).into();
                    let plot: Widget = Expanded::new(plot).into();
                    let children = if placement == LegendPlacement::Top {
                        [legend.clone(), gap, plot]
                    } else {
                        [plot, gap, legend.clone()]
                    };
                    // Tab goes through one chart before it goes to the next.
                    FocusTraversalGroup::new(
                        Column::new(children).cross_axis_alignment(CrossAxisAlignment::Start),
                    )
                    .into()
                }
            };
            SizedBox::new()
                .width(size.width)
                .height(size.height)
                .child(content)
                .into()
        })
        .into()
    }

    /// The axes and the marks at a size.
    fn plot(self: &Rc<Self>, size: Size) -> Widget {
        let plot = {
            let hidden = self.controller.hidden();
            let [x, y] = &*self.chart.axes;
            Rc::new(Plot::new(
                &Source {
                    chart: self.live.id(),
                    series: &self.chart.series,
                    hidden: &hidden,
                    axes: [x, y],
                    stacked: self.chart.stacked,
                    style: &self.style,
                    scaler: self.scaler,
                    direction: self.direction,
                    stacks: &self.live.stacks,
                },
                size,
            ))
        };
        let transition = self.live.show(plot.clone(), self.animation);
        let marks: Widget = CustomPaint::from_painter(
            size,
            PlotPainter {
                plot: plot.clone(),
                style: self.style.clone(),
                transition,
            },
        )
        .into();
        let marks = input::pointer(self, marks);
        let view = self.clone();
        let content = Builder::new(move |_| view.with_reading(&plot, &marks));
        let keys = self.clone();
        let focused = self.clone();
        Focus::new(content)
            .node(self.live.focus.clone())
            // The chart reports its focus along with its values.
            .include_semantics(false)
            .on_key_event(move |_, event| input::key(&keys, &event))
            .on_focus_change(move |has_focus| input::focus_changed(&focused, has_focus))
            .into()
    }

    /// The plot with the values the user is looking at on top. Only this part
    /// builds again when they look at others.
    fn with_reading(self: &Rc<Self>, plot: &Rc<Plot>, marks: &Widget) -> Widget {
        let highlight = self.controller.reading();
        let reading = highlight
            .and_then(|highlight| plot.read(highlight, &self.chart.axes))
            .map(Rc::new);
        self.live.focused.source().track();
        let focused = *self.live.focused.borrow();
        let keyboard =
            highlight.is_some_and(|highlight| highlight.keyboard && highlight.chart == plot.chart);

        let mut layers = vec![
            marks.clone(),
            CustomPaint::from_painter(
                plot.size,
                ReadingPainter {
                    plot: plot.clone(),
                    style: self.style.clone(),
                    reading: reading.clone(),
                    ring: focused && self.live.by_key.get(),
                },
            )
            .into(),
        ];
        if let Some(reading) = &reading {
            layers.push(readout::readout(plot, reading, &self.style));
        }
        let label = self.chart.label.as_deref().map_or_else(
            || {
                let names: Vec<&str> = self.chart.series.iter().map(|s| &*s.name).collect();
                names.join(", ")
            },
            str::to_owned,
        );
        let mut semantics = Semantics::new(Stack::new(layers))
            .role(SemanticRole::Image)
            .container(true)
            .exclude_semantics(true)
            .label(label)
            .focusable(true)
            .focused(focused);
        if let Some(reading) = &reading {
            // A pointer moves too fast to read all of it out.
            semantics = semantics.value(reading.text()).live_region(keyboard);
        }
        let step = |forward| {
            let view = self.clone();
            move || {
                input::step(&view, forward);
            }
        };
        let focus = self.live.focus.clone();
        semantics = semantics
            .on_increase(step(true))
            .on_decrease(step(false))
            .on_focus(move || focus.request_focus());
        if self.chart.on_select.is_some() {
            let view = self.clone();
            semantics = semantics.on_tap(move || {
                input::select(&view);
            });
        }
        semantics.into()
    }

    fn current_plot(&self) -> Option<Rc<Plot>> {
        self.live.plot.borrow().clone()
    }
}

fn bounded(constraints: Constraints) -> Size {
    let limit = |extent: f32, default| if extent.is_finite() { extent } else { default };
    Size::new(
        limit(constraints.max_width(), UNBOUNDED.width),
        limit(constraints.max_height(), UNBOUNDED.height),
    )
}
