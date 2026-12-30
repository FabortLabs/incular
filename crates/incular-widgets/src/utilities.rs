//! Diagnostics, debugging, keep-alive, and framework utility widgets.

use crate::{BoxShadow, Widget};
use incular_config::EdgeInsets;
use incular_config::TextDirection;
use incular_core::finite_non_negative;
use incular_core::{
    Color, ErrorDescription, FlutterError, FlutterErrorDetails, Offset, Rect, Size,
};
use incular_text::{FontWeight, TextStyle};
use std::{
    cell::RefCell,
    f32::consts::FRAC_PI_4,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};
use typed_builder::TypedBuilder;

type ErrorWidgetFactory = Rc<dyn Fn(&FlutterErrorDetails) -> Widget>;

thread_local! {
    static ERROR_WIDGET_FACTORY: RefCell<Option<ErrorWidgetFactory>> = const { RefCell::new(None) };
}

struct RestoreErrorWidgetFactory(Option<ErrorWidgetFactory>);

impl Drop for RestoreErrorWidgetFactory {
    fn drop(&mut self) {
        ERROR_WIDGET_FACTORY.with(|factory| {
            let _ = factory.replace(self.0.take());
        });
    }
}

/// Displays framework build or layout runtime errors cleanly on screen.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct ErrorWidget {
    #[builder(default = String::new(), setter(into))]
    message: String,
    #[builder(default = EdgeInsets::only(64., 96., 64., 12.))]
    padding: EdgeInsets,
    #[builder(default = 200.)]
    minimum_width: f32,
    #[builder(default = error_background_color())]
    background_color: Color,
}

impl Default for ErrorWidget {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl ErrorWidget {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with_message(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            ..Self::default()
        }
    }

    /// Overrides the error fallback for an operation on this UI thread.
    /// Nesting and unwinding restore the previous factory automatically;
    /// framework error reporting is independent of the chosen widget.
    pub fn with_builder<T>(
        builder: impl Fn(&FlutterErrorDetails) -> Widget + 'static,
        operation: impl FnOnce() -> T,
    ) -> T {
        let previous = ERROR_WIDGET_FACTORY.with(|factory| factory.replace(Some(Rc::new(builder))));
        let _restore = RestoreErrorWidgetFactory(previous);
        operation()
    }

    pub(crate) fn from_build_error(details: &FlutterErrorDetails, message: &str) -> Widget {
        let builder = ERROR_WIDGET_FACTORY.with(|factory| factory.borrow().clone());
        let Some(builder) = builder else {
            return Self::with_message(message).into();
        };
        match catch_unwind(AssertUnwindSafe(|| builder(details))) {
            Ok(widget) => widget,
            Err(payload) => {
                // The fallback itself failed. Do not call the same custom
                // factory again or let the secondary error abort the frame.
                let message = widget_panic_message(payload.as_ref(), "ErrorWidget builder failed");
                let fallback = FlutterErrorDetails::new(message)
                    .library("widgets library")
                    .context(ErrorDescription::new(
                        "while building the ErrorWidget fallback",
                    ));
                FlutterError::report_error(&fallback);
                Self::with_message(message).into()
            }
        }
    }

    pub(crate) fn recover_build(
        build: impl FnOnce() -> Widget,
        describe: impl FnOnce() -> (
            ErrorDescription,
            Option<&'static std::panic::Location<'static>>,
        ),
    ) -> Widget {
        Self::recover_build_result(build, describe, |fallback| fallback)
    }

    pub(crate) fn recover_optional_build(
        build: impl FnOnce() -> Option<Widget>,
        describe: impl FnOnce() -> ErrorDescription,
    ) -> Option<Widget> {
        Self::recover_build_result(build, || (describe(), None), Some)
    }

    fn recover_build_result<T>(
        build: impl FnOnce() -> T,
        describe: impl FnOnce() -> (
            ErrorDescription,
            Option<&'static std::panic::Location<'static>>,
        ),
        wrap_fallback: impl FnOnce(Widget) -> T,
    ) -> T {
        match catch_unwind(AssertUnwindSafe(build)) {
            Ok(result) => result,
            Err(payload) => {
                let message = widget_panic_message(payload.as_ref(), "widget builder failed");
                let (context, source) = describe();
                let details = FlutterErrorDetails::new(message)
                    .library("widgets library")
                    .context(context);
                let details = if let Some(source) = source {
                    details.information_collector(move || {
                        vec![
                            ErrorDescription::new(format!(
                                "The builder was created at {}:{}:{}.",
                                source.file(),
                                source.line(),
                                source.column(),
                            ))
                            .into(),
                        ]
                    })
                } else {
                    details
                };
                FlutterError::report_error(&details);
                wrap_fallback(Self::from_build_error(&details, message))
            }
        }
    }

    /// Overrides the minimum text width required to use horizontal padding.
    #[must_use]
    pub fn minimum_width(mut self, width: f32) -> Self {
        self.minimum_width = finite_non_negative(width);
        self
    }

    /// Sets the background without changing any other error box.
    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = color;
        self
    }

    /// Overrides the conditional diagnostic text inset.
    #[must_use]
    pub fn padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = padding.normalized();
        self
    }
}

fn widget_panic_message<'a>(
    payload: &'a (dyn std::any::Any + Send),
    fallback: &'static str,
) -> &'a str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or(fallback)
}

impl From<ErrorWidget> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ErrorWidget) -> Self {
        // A fallback must not depend on an ambient Directionality or theme:
        // those may be missing precisely because an ancestor failed to build.
        crate::CustomPaint::from_painter(Size::new(100_000., 100_000.), ErrorBoxPainter(value))
            .into()
    }
}

struct ErrorBoxPainter(ErrorWidget);

impl crate::CustomPainter for ErrorBoxPainter {
    fn paint(&self, size: Size) -> incular_rendering::DisplayList {
        use incular_core::Transform;
        use incular_rendering::{DisplayList, PaintCommand};
        use incular_text::{TextAlign, TextEngine, TextLayoutOptions};

        let mut output = DisplayList::new();
        let widget = &self.0;
        output.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, size),
            color: widget.background_color,
        });
        if widget.message.is_empty() {
            return output;
        }
        let padding = widget.padding.normalized();
        let horizontal = padding.left + padding.right;
        let inset_width = size.width > horizontal + finite_non_negative(widget.minimum_width);
        let (width, left) = if inset_width {
            (size.width - horizontal, padding.left)
        } else {
            (size.width, 0.)
        };
        let style = error_text_style();
        let paragraph = TextEngine::with_shared(|engine| {
            engine.layout_with_options(
                &widget.message,
                &style,
                TextLayoutOptions::new(Some(width), TextAlign::Left)
                    .text_direction(TextDirection::Ltr),
            )
        });
        let top = if size.height > padding.top + paragraph.metrics.size.height + padding.bottom {
            padding.top
        } else {
            0.
        };
        output.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(left, top)),
        });
        for line in paragraph.lines.iter() {
            for run in line.runs.iter() {
                output.push(PaintCommand::GlyphRun {
                    run: run.clone(),
                    color: style.effective_foreground_color(),
                });
            }
        }
        output.push(PaintCommand::PopTransform);
        output
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self.0 != old.0
    }
}

/// Flutter's `RenderErrorBox.backgroundColor`: red in debug builds, a light
/// gray otherwise.
fn error_background_color() -> Color {
    if cfg!(debug_assertions) {
        Color::rgba(0x90, 0x00, 0x00, 0xF0)
    } else {
        Color::rgba(0xC0, 0xC0, 0xC0, 0xF0)
    }
}

/// Flutter's `RenderErrorBox.textStyle`: a yellow bold monospace font in
/// debug builds, and a dark gray sans-serif font otherwise.
fn error_text_style() -> TextStyle {
    if cfg!(debug_assertions) {
        TextStyle::new()
            .color(Color::rgba(0xFF, 0xFF, 0x66, 0xFF))
            .font_family("monospace")
            .font_size(14.0)
            .font_weight(FontWeight::BOLD)
    } else {
        TextStyle::new()
            .color(Color::rgba(0x30, 0x30, 0x30, 0xFF))
            .font_family("sans-serif")
            .font_size(18.0)
    }
}

/// Where a [`Banner`] is positioned relative to the ambient layout direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BannerLocation {
    #[default]
    TopStart,
    TopEnd,
    BottomStart,
    BottomEnd,
}

const BANNER_OFFSET: f32 = 40.0;
const BANNER_HEIGHT: f32 = 12.0;
const BANNER_BOTTOM_OFFSET: f32 = BANNER_OFFSET + std::f32::consts::FRAC_1_SQRT_2 * BANNER_HEIGHT;

fn default_banner_color() -> Color {
    Color::rgba(183, 28, 28, 160)
}

fn default_banner_text_style() -> TextStyle {
    TextStyle::new()
        .color(Color::WHITE)
        .font_size(BANNER_HEIGHT * 0.85)
        .font_weight(FontWeight::W900)
        .height(Some(1.0))
}

fn default_banner_shadow() -> BoxShadow {
    BoxShadow::new(Color::rgba(0, 0, 0, 127), Offset::ZERO, 6.0, 0.0)
}

/// The local geometry used by the retained banner painter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BannerGeometry {
    pub translation: Offset,
    pub rotation: f32,
    pub rect: Rect,
}

/// Computes Flutter's fixed 45-degree corner geometry in logical pixels.
pub(crate) fn banner_geometry(
    size: Size,
    location: BannerLocation,
    layout_direction: TextDirection,
) -> BannerGeometry {
    let x = match (layout_direction, location) {
        (TextDirection::Rtl, BannerLocation::TopStart) => size.width,
        (TextDirection::Ltr, BannerLocation::TopStart) => 0.0,
        (TextDirection::Rtl, BannerLocation::TopEnd) => 0.0,
        (TextDirection::Ltr, BannerLocation::TopEnd) => size.width,
        (TextDirection::Rtl, BannerLocation::BottomStart) => size.width - BANNER_BOTTOM_OFFSET,
        (TextDirection::Ltr, BannerLocation::BottomStart) => BANNER_BOTTOM_OFFSET,
        (TextDirection::Rtl, BannerLocation::BottomEnd) => BANNER_BOTTOM_OFFSET,
        (TextDirection::Ltr, BannerLocation::BottomEnd) => size.width - BANNER_BOTTOM_OFFSET,
    };
    let y = match location {
        BannerLocation::TopStart | BannerLocation::TopEnd => 0.0,
        BannerLocation::BottomStart | BannerLocation::BottomEnd => {
            size.height - BANNER_BOTTOM_OFFSET
        }
    };
    let rotation = match (layout_direction, location) {
        (TextDirection::Rtl, BannerLocation::TopStart | BannerLocation::BottomEnd)
        | (TextDirection::Ltr, BannerLocation::BottomStart | BannerLocation::TopEnd) => FRAC_PI_4,
        (TextDirection::Ltr, BannerLocation::TopStart | BannerLocation::BottomEnd)
        | (TextDirection::Rtl, BannerLocation::BottomStart | BannerLocation::TopEnd) => -FRAC_PI_4,
    };
    BannerGeometry {
        translation: Offset::new(x, y),
        rotation,
        rect: Rect::from_origin_size(
            Offset::new(-BANNER_OFFSET, BANNER_OFFSET - BANNER_HEIGHT),
            Size::new(BANNER_OFFSET * 2.0, BANNER_HEIGHT),
        ),
    }
}

/// Converts Flutter's public blur-radius convention to the sigma used by the
/// renderer-neutral compositor.
/// The text shadow a `Text` render blurs through its retained drop-shadow
/// layer: the first visible one with a blur radius. Sharp shadows paint as
/// exact offset glyph copies and need no layer.
pub(crate) fn layered_text_shadow(
    shadows: &[incular_text::TextShadow],
) -> Option<incular_text::TextShadow> {
    shadows
        .iter()
        .copied()
        .find(|shadow| shadow.blur_radius > 0.0 && shadow.color.alpha > 0)
}

pub(crate) fn banner_shadow_sigma(blur_radius: f32) -> f32 {
    let radius = finite_non_negative(blur_radius);
    if radius > 0.0 {
        radius * 0.57735 + 0.5
    } else {
        0.0
    }
}

/// Displays a diagonal message above the corner of another widget.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct Banner {
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
    #[builder(setter(into))]
    message: String,
    #[builder(default, setter(strip_option))]
    text_direction: Option<TextDirection>,
    location: BannerLocation,
    #[builder(default, setter(strip_option))]
    layout_direction: Option<TextDirection>,
    #[builder(default = default_banner_color())]
    color: Color,
    #[builder(default = default_banner_text_style())]
    text_style: TextStyle,
    #[builder(default = default_banner_shadow())]
    shadow: BoxShadow,
}

impl Banner {
    /// Creates a banner with Flutter's documented diagnostic defaults.
    #[must_use]
    pub fn new(message: impl Into<String>, location: BannerLocation) -> Self {
        Self {
            child: None,
            message: message.into(),
            text_direction: None,
            location,
            layout_direction: None,
            color: default_banner_color(),
            text_style: default_banner_text_style(),
            shadow: default_banner_shadow(),
        }
    }

    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    #[must_use]
    pub fn text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = Some(direction);
        self
    }

    #[must_use]
    pub fn layout_direction(mut self, direction: TextDirection) -> Self {
        self.layout_direction = Some(direction);
        self
    }

    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    #[must_use]
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.text_style = style;
        self
    }

    #[must_use]
    pub fn shadow(mut self, shadow: BoxShadow) -> Self {
        self.shadow = shadow;
        self
    }

    #[must_use]
    pub fn location(&self) -> BannerLocation {
        self.location
    }

    #[must_use]
    pub fn configured_text_direction(&self) -> Option<TextDirection> {
        self.text_direction
    }

    #[must_use]
    pub fn configured_layout_direction(&self) -> Option<TextDirection> {
        self.layout_direction
    }

    #[must_use]
    pub fn color_value(&self) -> Color {
        self.color
    }

    #[must_use]
    pub fn text_style_value(&self) -> &TextStyle {
        &self.text_style
    }

    #[must_use]
    pub fn shadow_value(&self) -> BoxShadow {
        self.shadow
    }
}

impl From<Banner> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Banner) -> Self {
        Widget::from_kind(crate::WidgetKind::Banner {
            message: value.message,
            text_direction: value.text_direction,
            location: value.location,
            layout_direction: value.layout_direction,
            color: value.color,
            text_style: Box::new(value.text_style),
            shadow: value.shadow,
            child: value.child,
        })
    }
}

/// Displays the `DEBUG` banner only when the crate is built with assertions.
///
/// The widget is opt-in: applications must place it in their tree (or enable
/// the corresponding `MaterialApp` policy) before any banner is rendered.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct CheckedModeBanner {
    #[builder(setter(into))]
    child: Widget,
}

impl CheckedModeBanner {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
        }
    }

    /// Returns whether this build includes checked/debug assertions.
    #[must_use]
    pub const fn is_enabled() -> bool {
        cfg!(debug_assertions)
    }
}

impl From<CheckedModeBanner> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: CheckedModeBanner) -> Self {
        if cfg!(debug_assertions) {
            Banner::new("DEBUG", BannerLocation::TopEnd)
                .text_direction(TextDirection::Ltr)
                .layout_direction(TextDirection::Ltr)
                .child(value.child)
                .into()
        } else {
            value.child
        }
    }
}

/// Standalone runtime performance overlay.
///
/// Shows the owning application's diagnostics while it is mounted: all of
/// them with [`Self::all_enabled`], or graphs of the statistics selected with
/// [`Self::with_options_mask`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PerformanceOverlay {
    mode: PerformanceOverlayMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PerformanceOverlayMode {
    Full,
    Selected(u32),
}

impl Default for PerformanceOverlayMode {
    fn default() -> Self {
        Self::Selected(0)
    }
}

/// Selects a statistic or graph in a masked performance overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PerformanceOverlayOption {
    DisplayRasterizerStatistics,
    VisualizeRasterizerStatistics,
    DisplayEngineStatistics,
    VisualizeEngineStatistics,
}

impl PerformanceOverlayOption {
    #[must_use]
    pub const fn mask(self) -> u32 {
        1 << self as u8
    }
}

impl PerformanceOverlay {
    /// The preferred logical height of one selected graph row.
    pub const GRAPH_HEIGHT: f32 = 80.;

    /// An overlay that selects no statistic and takes no height, as Flutter's
    /// `PerformanceOverlay()` does.
    #[must_use]
    pub const fn new() -> Self {
        Self::with_options_mask(0)
    }

    /// Shows the host's complete performance panel while the widget is mounted.
    /// A standalone tree without an application host has no metrics to show.
    #[must_use]
    pub const fn all_enabled() -> Self {
        Self {
            mode: PerformanceOverlayMode::Full,
        }
    }

    /// Opts into compositor-style graph rows. The display and visualize bits
    /// for the same category share one 80-logical-pixel row. Unrecognized
    /// bits are ignored. Without a runtime host the layout is still reserved,
    /// but there are no measurements to paint.
    #[must_use]
    pub const fn with_options_mask(mask: u32) -> Self {
        Self {
            mode: PerformanceOverlayMode::Selected(mask & 0b1111),
        }
    }
}

impl From<PerformanceOverlay> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: PerformanceOverlay) -> Self {
        match value.mode {
            PerformanceOverlayMode::Full => {
                let panel = crate::Directionality::new(
                    crate::TextDirection::Ltr,
                    HostPerformanceOverlay::widget(),
                );
                // Diagnostics never keep input from the widgets beneath them.
                crate::IgnorePointer::new(crate::RepaintBoundary::new(panel))
                    .ignoring(true)
                    .into()
            }
            PerformanceOverlayMode::Selected(mask) => {
                let rows = (mask & 0b0011 != 0) as u32 + (mask & 0b1100 != 0) as u32;
                let size = crate::SizedBox::new()
                    .width(f32::INFINITY)
                    .height(rows as f32 * PerformanceOverlay::GRAPH_HEIGHT);
                let panel = if rows == 0 {
                    size
                } else {
                    size.child(crate::Directionality::new(
                        crate::TextDirection::Ltr,
                        HostPerformanceOverlay::widget_for_mask(mask),
                    ))
                };
                crate::IgnorePointer::new(crate::RepaintBoundary::new(panel))
                    .ignoring(true)
                    .into()
            }
        }
    }
}

/// Runtime data source for the performance overlay selected by WidgetsApp.
/// It is an inherited host service, not a window- or application-wide
/// rebuild subscription.
#[doc(hidden)]
#[derive(Clone)]
pub struct HostPerformanceOverlay {
    changes: incular_core::reactivity::DependencySource,
    build: Rc<dyn Fn() -> Widget>,
    build_masked: Option<Rc<dyn Fn(u32) -> Widget>>,
}

impl HostPerformanceOverlay {
    #[must_use]
    pub fn new(
        changes: incular_core::reactivity::DependencySource,
        build: impl Fn() -> Widget + 'static,
    ) -> Self {
        Self {
            changes,
            build: Rc::new(build),
            build_masked: None,
        }
    }

    #[must_use]
    pub fn with_masked_builder(mut self, build: impl Fn(u32) -> Widget + 'static) -> Self {
        self.build_masked = Some(Rc::new(build));
        self
    }

    pub(crate) fn widget() -> Widget {
        crate::Builder::new(|context| {
            let Some(host) = context.depend_on_shared::<Self>() else {
                return crate::SizedBox::shrink().into();
            };
            let _ = host.changes.track();
            (host.build)()
        })
        .into()
    }

    fn widget_for_mask(mask: u32) -> Widget {
        crate::Builder::new(move |context| {
            let Some(host) = context.depend_on_shared::<Self>() else {
                return crate::SizedBox::shrink().into();
            };
            let Some(build) = &host.build_masked else {
                return crate::SizedBox::shrink().into();
            };
            let _ = host.changes.track();
            build(mask)
        })
        .into()
    }
}
