//! Slider anatomy and value constraints.

use crate::{direction::text_direction, theme::ControlTheme};
use incular_config::{Axis, TextDirection};
use incular_core::{Color, KeyboardKey, NamedKey, Offset, Rect, Size};
use incular_rendering::{Border, Canvas, DisplayList, RRect};
use incular_semantics::{Role as SemanticRole, SemanticAction, SemanticState};
use incular_widgets::{
    CustomPaint, CustomPainter, DragStartDetails, DragUpdateDetails, FocusNode, GestureDetector,
    HitTestBehavior, KeyboardListener, LimitedBox, Semantics, SizedBox, TapUpDetails, Widget,
};
use smart_default::SmartDefault;
use std::cell::Cell;
use std::rc::Rc;
use typed_builder::TypedBuilder;

/// Neutral two-thumb range values shared by styled range-slider adapters.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RangeValues {
    pub start: f32,
    pub end: f32,
}

impl RangeValues {
    #[must_use]
    pub const fn new(start: f32, end: f32) -> Self {
        Self { start, end }
    }

    #[must_use]
    pub fn normalized(self) -> Self {
        if self.start <= self.end {
            self
        } else {
            Self::new(self.end, self.start)
        }
    }
}

/// Identifies one logical thumb of a neutral range slider.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeThumb {
    Start,
    End,
}

/// Retained value/constraint owner for two-thumb sliders.
///
/// Material and other design systems provide visuals and vocabulary while this
/// model owns normalization, quantization, separation, no-op filtering and the
/// revision that invalidates presentation.
#[doc(hidden)]
#[derive(Clone)]
pub struct RangeSliderModel {
    values: Rc<Cell<RangeValues>>,
    revision: Rc<Cell<u64>>,
    min: f32,
    max: f32,
    step: f32,
    minimum_separation: f32,
}

impl RangeSliderModel {
    #[must_use]
    pub fn new(
        values: RangeValues,
        min: f32,
        max: f32,
        step: f32,
        minimum_separation: f32,
    ) -> Self {
        let min = min.min(max);
        let max = max.max(min);
        let span = (max - min).max(f32::EPSILON);
        let step = if step.is_finite() {
            step.abs().max(f32::EPSILON)
        } else {
            0.01_f32.min(span)
        };
        let minimum_separation = if minimum_separation.is_finite() {
            minimum_separation.max(0.0).min(span)
        } else {
            0.0
        };
        let mut values = values.normalized();
        values.start = values.start.clamp(min, max);
        values.end = values
            .end
            .clamp((values.start + minimum_separation).min(max), max);
        let model = Self {
            values: Rc::new(Cell::new(values)),
            revision: Rc::new(Cell::new(0)),
            min,
            max,
            step,
            minimum_separation,
        };
        let normalized = model.normalize(values);
        model.values.set(normalized);
        model
    }

    #[must_use]
    pub fn values(&self) -> RangeValues {
        self.values.get()
    }

    #[must_use]
    pub fn revision(&self) -> Rc<Cell<u64>> {
        self.revision.clone()
    }

    #[must_use]
    pub const fn min(&self) -> f32 {
        self.min
    }

    #[must_use]
    pub const fn max(&self) -> f32 {
        self.max
    }

    #[must_use]
    pub const fn step(&self) -> f32 {
        self.step
    }

    #[must_use]
    pub const fn minimum_separation(&self) -> f32 {
        self.minimum_separation
    }

    #[must_use]
    pub fn quantize(&self, raw: f32) -> f32 {
        ((raw.clamp(self.min, self.max) - self.min) / self.step)
            .round()
            .mul_add(self.step, self.min)
            .clamp(self.min, self.max)
    }

    #[must_use]
    pub fn adjust(&self, thumb: RangeThumb, delta: f32) -> Option<RangeValues> {
        let current = self.values();
        let raw = match thumb {
            RangeThumb::Start => current.start + delta,
            RangeThumb::End => current.end + delta,
        };
        self.set_thumb(thumb, raw)
    }

    #[must_use]
    pub fn set_thumb(&self, thumb: RangeThumb, raw: f32) -> Option<RangeValues> {
        let mut next = self.values();
        match thumb {
            RangeThumb::Start => {
                next.start = self
                    .quantize(raw)
                    .min((next.end - self.minimum_separation).max(self.min));
            }
            RangeThumb::End => {
                next.end = self
                    .quantize(raw)
                    .max((next.start + self.minimum_separation).min(self.max));
            }
        }
        self.commit(next)
    }

    #[must_use]
    pub fn set_from_origin(
        &self,
        thumb: RangeThumb,
        origin: RangeValues,
        total_delta_value: f32,
    ) -> Option<RangeValues> {
        let raw = match thumb {
            RangeThumb::Start => origin.start + total_delta_value,
            RangeThumb::End => origin.end + total_delta_value,
        };
        self.set_thumb(thumb, raw)
    }

    #[must_use]
    pub fn set_edge(&self, thumb: RangeThumb, maximum: bool) -> Option<RangeValues> {
        self.set_thumb(thumb, if maximum { self.max } else { self.min })
    }

    fn normalize(&self, mut values: RangeValues) -> RangeValues {
        values = values.normalized();
        values.start = self.quantize(values.start);
        values.end = self.quantize(values.end);
        if values.end - values.start < self.minimum_separation {
            values.end = (values.start + self.minimum_separation).min(self.max);
            if values.end - values.start < self.minimum_separation {
                values.start = (values.end - self.minimum_separation).max(self.min);
            }
        }
        values
    }

    fn commit(&self, values: RangeValues) -> Option<RangeValues> {
        let next = self.normalize(values);
        if next == self.values.get() {
            return None;
        }
        self.values.set(next);
        self.revision.set(
            self.revision
                .get()
                .checked_add(1)
                .expect("revision exhausted"),
        );
        Some(next)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, TypedBuilder, SmartDefault)]
pub struct Range {
    #[builder(default = 0.0)]
    pub min: f32,
    #[default(1.0)]
    #[builder(default = 1.0)]
    pub max: f32,
    #[default(0.01)]
    #[builder(default = 0.01)]
    pub step: f32,
}
impl Range {
    #[must_use]
    pub fn clamp(self, value: f32) -> f32 {
        let step = self.step.max(f32::EPSILON);
        ((value.clamp(self.min, self.max) - self.min) / step)
            .round()
            .mul_add(step, self.min)
            .clamp(self.min, self.max)
    }

    /// How far along `value` is, as screen readers say it when the app gives
    /// no words of its own.
    #[must_use]
    pub fn percentage(self, value: f32) -> String {
        let length = (self.max - self.min).max(f32::EPSILON);
        format!("{:.0}%", (self.clamp(value) - self.min) / length * 100.0)
    }
}

#[derive(Clone, TypedBuilder)]
pub struct Root {
    #[builder(
        default = Rc::new(Cell::new(0.0)),
        setter(
            fn transform(value: f32) -> Rc<Cell<f32>> {
                Rc::new(Cell::new(value))
            }
        )
    )]
    value: Rc<Cell<f32>>,
    #[builder(default = Rc::new(Cell::new(0)), setter(skip))]
    revision: Rc<Cell<u64>>,
    #[builder(default)]
    range: Range,
    #[builder(default, setter(strip_option))]
    interaction_step: Option<f32>,
    #[builder(default = Axis::Horizontal)]
    orientation: Axis,
    #[builder(default = true)]
    enabled: bool,
    #[builder(default, setter(strip_option))]
    secondary_value: Option<f32>,
    #[builder(default, setter(strip_option))]
    active_track_color: Option<Color>,
    #[builder(default, setter(strip_option))]
    inactive_track_color: Option<Color>,
    #[builder(default, setter(strip_option))]
    secondary_track_color: Option<Color>,
    #[builder(default, setter(strip_option))]
    thumb_color: Option<Color>,
    #[builder(default = true)]
    tap_enabled: bool,
    #[builder(default = true)]
    drag_enabled: bool,
    #[builder(default, setter(strip_option, into))]
    semantic_value: Option<String>,
    #[builder(default, setter(strip_option))]
    track_extent: Option<f32>,
    #[builder(default, setter(strip_option))]
    rtl: Option<bool>,
    #[builder(default = FocusNode::new(), setter(skip))]
    focus_node: FocusNode,
    #[builder(default)]
    autofocus: bool,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn(f32) + 'static>>
            where
                F: Fn(f32) + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_change: Option<Rc<dyn Fn(f32) + 'static>>,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn(f32) + 'static>>
            where
                F: Fn(f32) + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_change_start: Option<Rc<dyn Fn(f32) + 'static>>,
    #[builder(
        default,
        setter(
            fn transform<F>(callback: F) -> Option<Rc<dyn Fn(f32) + 'static>>
            where
                F: Fn(f32) + 'static,
            {
                Some(Rc::new(callback))
            }
        )
    )]
    on_change_end: Option<Rc<dyn Fn(f32) + 'static>>,
}

/// The length of a track that nothing bounds: `_RenderSlider`'s
/// `_minPreferredTrackWidth`.
const UNBOUNDED_TRACK_EXTENT: f32 = 144.;

/// What the default slider looks like.
#[derive(Clone, Copy)]
struct Look {
    ratio: f32,
    secondary_ratio: Option<f32>,
    rtl: bool,
    thickness: f32,
    radius: f32,
    thumb_size: f32,
    thumb_border: Border,
    inactive_color: Color,
    active_color: Color,
    secondary_color: Color,
    thumb_color: Color,
}

/// Paints the default slider, and tells the gestures how long the slider is.
struct SliderPainter {
    orientation: Axis,
    /// `None` if the application draws the slider.
    track: Option<Look>,
    laid_out: Rc<Cell<f32>>,
}

impl SliderPainter {
    /// The rectangle from `start` to `end` along the slider, which is
    /// `thickness` wide in the middle of it. Vertical sliders start at the
    /// bottom.
    fn along(&self, size: Size, start: f32, end: f32, thickness: f32) -> Rect {
        match self.orientation {
            Axis::Horizontal => Rect::from_origin_size(
                Offset::new(start, (size.height - thickness) * 0.5),
                Size::new(end - start, thickness),
            ),
            Axis::Vertical => Rect::from_origin_size(
                Offset::new((size.width - thickness) * 0.5, size.height - end),
                Size::new(thickness, end - start),
            ),
        }
    }
}

impl CustomPainter for SliderPainter {
    fn paint(&self, size: Size) -> DisplayList {
        let extent = match self.orientation {
            Axis::Horizontal => size.width,
            Axis::Vertical => size.height,
        };
        self.laid_out.set(extent.max(1.));
        let Some(track) = &self.track else {
            return DisplayList::default();
        };
        let rtl = track.rtl;
        let mut canvas = Canvas::default();
        let mut bar = |ratio: f32, color| {
            let length = (extent * ratio).max(track.thickness).min(extent);
            let (start, end) = if rtl {
                (extent - length, extent)
            } else {
                (0., length)
            };
            let rect = self.along(size, start, end, track.thickness);
            canvas.rrect(RRect::uniform(rect, track.radius), color);
        };
        bar(1., track.inactive_color);
        if let Some(ratio) = track.secondary_ratio {
            bar(ratio, track.secondary_color);
        }
        bar(track.ratio, track.active_color);
        let ratio = if rtl { 1. - track.ratio } else { track.ratio };
        let start = (extent * ratio - track.thumb_size * 0.5)
            .min(extent - track.thumb_size)
            .max(0.);
        let rect = self.along(size, start, start + track.thumb_size, track.thumb_size);
        let thumb = RRect::uniform(rect, track.thumb_size * 0.5);
        canvas.rrect(thumb, track.thumb_color);
        if track.thumb_border.width > 0. {
            canvas.border(thumb, track.thumb_border);
        }
        canvas.finish()
    }

    /// A rebuilt slider has a new cell to fill in.
    fn should_repaint(&self, _old: &Self) -> bool {
        true
    }
}

impl Default for Root {
    fn default() -> Self {
        Self::builder().build()
    }
}
impl Root {
    #[must_use]
    pub fn new() -> Self {
        Self::builder().build()
    }
    #[must_use]
    pub fn value(self, value: f32) -> Self {
        self.value.set(self.range.clamp(value));
        self
    }
    #[must_use]
    pub fn range(mut self, min: f32, max: f32) -> Self {
        self.range.min = min.min(max);
        self.range.max = max.max(min);
        self.value.set(self.range.clamp(self.value.get()));
        self
    }
    #[must_use]
    pub fn step(mut self, value: f32) -> Self {
        self.range.step = value.abs().max(f32::EPSILON);
        self
    }
    /// Sets the keyboard and accessibility adjustment separately from
    /// pointer quantization. Ordinary discrete sliders use the same step.
    #[must_use]
    pub fn interaction_step(mut self, step: f32) -> Self {
        self.interaction_step = (step.is_finite() && step > 0.).then_some(step);
        self
    }

    #[must_use]
    pub fn vertical(mut self) -> Self {
        self.orientation = Axis::Vertical;
        self
    }
    #[must_use]
    pub fn disabled(mut self, value: bool) -> Self {
        self.enabled = !value;
        self
    }

    /// Sets the optional secondary progress segment used by Material sliders.
    #[must_use]
    pub fn secondary_value(mut self, value: Option<f32>) -> Self {
        self.secondary_value = value.map(|value| self.range.clamp(value));
        self
    }

    #[must_use]
    pub fn active_track_color(mut self, value: Color) -> Self {
        self.active_track_color = Some(value);
        self
    }

    #[must_use]
    pub fn inactive_track_color(mut self, value: Color) -> Self {
        self.inactive_track_color = Some(value);
        self
    }

    #[must_use]
    pub fn secondary_track_color(mut self, value: Color) -> Self {
        self.secondary_track_color = Some(value);
        self
    }

    #[must_use]
    pub fn thumb_color(mut self, value: Color) -> Self {
        self.thumb_color = Some(value);
        self
    }

    /// Controls whether tapping the track activates the slider.  Material's
    /// `SliderInteraction` maps its tap policies to this headless flag.
    #[must_use]
    pub fn tap_enabled(mut self, value: bool) -> Self {
        self.tap_enabled = value;
        self
    }

    /// Controls whether dragging the thumb/track changes the value.
    #[must_use]
    pub fn drag_enabled(mut self, value: bool) -> Self {
        self.drag_enabled = value;
        self
    }

    /// Overrides the semantic value string while retaining the numeric value
    /// for the control's range mechanics.
    #[must_use]
    pub fn semantic_value(mut self, value: impl Into<String>) -> Self {
        self.semantic_value = Some(value.into());
        self
    }

    /// Fixes the length of the track. A slider without one is as long as its
    /// parent lets it be.
    #[must_use]
    pub fn track_extent(mut self, value: f32) -> Self {
        self.track_extent = Some(value.max(1.0));
        self
    }

    /// Sets whether a horizontal slider grows from right to left: its track,
    /// taps, drags and the left and right arrow keys. By default it follows
    /// the text direction around it. Assistive technology asks for more or
    /// less, which means the same in both directions.
    #[must_use]
    pub fn rtl(mut self, value: bool) -> Self {
        self.rtl = Some(value);
        self
    }

    /// Associates a retained focus node with the slider's keyboard surface.
    #[must_use]
    pub fn focus_node(mut self, value: FocusNode) -> Self {
        self.focus_node = value;
        self
    }

    /// Requests the slider focus when its retained element is mounted.
    #[must_use]
    pub fn autofocus(mut self, value: bool) -> Self {
        self.autofocus = value;
        self
    }
    #[must_use]
    pub fn child(mut self, value: impl Into<Widget>) -> Self {
        self.child = Some(value.into());
        self
    }
    #[must_use]
    pub fn on_value_change(mut self, cb: impl Fn(f32) + 'static) -> Self {
        self.on_change = Some(Rc::new(cb));
        self
    }

    /// Registers a callback at the beginning of a retained drag.
    #[must_use]
    pub fn on_change_start(mut self, cb: impl Fn(f32) + 'static) -> Self {
        self.on_change_start = Some(Rc::new(cb));
        self
    }

    /// Registers a callback when a retained drag ends.
    #[must_use]
    pub fn on_change_end(mut self, cb: impl Fn(f32) + 'static) -> Self {
        self.on_change_end = Some(Rc::new(cb));
        self
    }

    /// Resolves the default slider anatomy from the active control theme.
    /// Applications can still replace the complete visual with [`Root::child`]
    /// while retaining the descriptor's value and callback policy.
    ///
    /// It knows no text direction around it: without [`Root::rtl`] it grows
    /// from left to right.
    #[must_use]
    pub fn build(&self, theme: &ControlTheme) -> Widget {
        self.build_in(theme, TextDirection::Ltr)
    }

    fn build_in(&self, theme: &ControlTheme, direction: TextDirection) -> Widget {
        let rtl = self.orientation == Axis::Horizontal
            && self.rtl.unwrap_or(direction == TextDirection::Rtl);
        let current_value = self.range.clamp(self.value.get());
        self.value.set(current_value);
        let part = |value: f32| {
            ((value - self.range.min) / (self.range.max - self.range.min).max(f32::EPSILON))
                .clamp(0., 1.)
        };
        let laid_out = Rc::new(Cell::new(
            self.track_extent.unwrap_or(UNBOUNDED_TRACK_EXTENT),
        ));
        let track = self.child.is_none().then(|| Look {
            ratio: part(current_value),
            secondary_ratio: self.secondary_value.map(part),
            rtl,
            thickness: theme.slider.track_height.max(1.),
            radius: theme.slider.radius,
            thumb_size: theme.slider.thumb_size.max(theme.slider.track_height),
            thumb_border: Border::new(
                theme.button.border_width,
                if self.enabled {
                    self.inactive_track_color
                        .unwrap_or(theme.colors.border_strong)
                } else {
                    theme.colors.disabled_foreground
                },
            ),
            inactive_color: if self.enabled {
                self.inactive_track_color
                    .unwrap_or(theme.colors.border_strong)
            } else {
                theme.colors.disabled_surface
            },
            active_color: self.active_track_color.unwrap_or(if self.enabled {
                theme.colors.accent
            } else {
                theme.colors.disabled_foreground
            }),
            secondary_color: self
                .secondary_track_color
                .unwrap_or(theme.colors.accent_active),
            thumb_color: self.thumb_color.unwrap_or(theme.colors.surface),
        });
        let paint = CustomPaint::from_painter(
            Size::ZERO,
            SliderPainter {
                orientation: self.orientation,
                track,
                laid_out: laid_out.clone(),
            },
        );
        let visual: Widget = match (&self.child, track) {
            (Some(child), _) => paint.child(child.clone()).into(),
            (None, track) => {
                let along = self.track_extent.unwrap_or(f32::INFINITY);
                let across = track.map_or(0., |track| track.thumb_size);
                // Without an extent the track takes all the room there is.
                let (width, height, limit_width, limit_height) = match self.orientation {
                    Axis::Horizontal => (along, across, UNBOUNDED_TRACK_EXTENT, f32::INFINITY),
                    Axis::Vertical => (across, along, f32::INFINITY, UNBOUNDED_TRACK_EXTENT),
                };
                let sized = SizedBox::new().width(width).height(height).child(paint);
                if self.track_extent.is_some() {
                    sized.into()
                } else {
                    LimitedBox::new(sized)
                        .max_width(limit_width)
                        .max_height(limit_height)
                        .into()
                }
            }
        };
        let value = self.value.clone();
        let revision = self.revision.clone();
        let range = self.range;
        let orientation = self.orientation;
        let callback = self.on_change.clone();
        let tap = {
            let value = value.clone();
            let revision = revision.clone();
            let callback = callback.clone();
            let laid_out = laid_out.clone();
            move |details: TapUpDetails| {
                let track_extent = laid_out.get();
                let axis_position = if orientation == Axis::Horizontal {
                    details.local_position.x
                } else {
                    track_extent - details.local_position.y
                };
                let mut tapped_ratio = (axis_position / track_extent).clamp(0.0, 1.0);
                if rtl {
                    tapped_ratio = 1.0 - tapped_ratio;
                }
                let next = range.clamp(range.min + tapped_ratio * (range.max - range.min));
                update_value(&value, &revision, callback.as_deref(), next);
            }
        };
        let drag_value = value.clone();
        let drag_revision = revision.clone();
        let drag_callback = callback.clone();
        let drag_start_callback = self.on_change_start.clone();
        let drag_end_callback = self.on_change_end.clone();
        let drag_started = Rc::new(Cell::new(false));
        let drag_started_for_update = drag_started.clone();
        // Flutter's `_currentDragValue`: seeded from the value where the drag
        // starts, then moved by each update's primary delta and clamped only
        // when it is reported.
        let drag_position = Rc::new(Cell::new(current_value));
        let drag_start = {
            let drag_value = value.clone();
            let drag_position = drag_position.clone();
            move |_: DragStartDetails| drag_position.set(drag_value.get())
        };
        let drag = move |details: DragUpdateDetails| {
            let primary = details.primary_delta.unwrap_or(0.);
            let track_extent = laid_out.get();
            let travel = if orientation == Axis::Horizontal {
                let direction = if rtl { -1.0 } else { 1.0 };
                direction * primary / track_extent
            } else {
                -primary / track_extent
            };
            drag_position.set(drag_position.get() + travel * (range.max - range.min));
            let next = range.clamp(drag_position.get());
            if (next - drag_value.get()).abs() <= f32::EPSILON {
                return;
            }
            if !drag_started_for_update.replace(true)
                && let Some(callback) = &drag_start_callback
            {
                callback(next);
            }
            drag_value.set(next);
            drag_revision.set(
                drag_revision
                    .get()
                    .checked_add(1)
                    .expect("revision exhausted"),
            );
            if let Some(callback) = &drag_callback {
                callback(next);
            }
        };
        let mut interactive: Widget = if self.enabled && (self.tap_enabled || self.drag_enabled) {
            let detector = GestureDetector::new(visual).behavior(HitTestBehavior::Opaque);
            let detector = if self.tap_enabled {
                detector.on_tap_up(tap)
            } else {
                detector
            };
            if self.drag_enabled && orientation == Axis::Horizontal {
                let detector = detector
                    .on_horizontal_drag_start(drag_start)
                    .on_horizontal_drag_update(drag);
                if let Some(callback) = drag_end_callback {
                    let drag_value = value.clone();
                    let drag_started = drag_started.clone();
                    detector
                        .on_horizontal_drag_end(move |_| {
                            if drag_started.replace(false) {
                                callback(drag_value.get());
                            }
                        })
                        .into()
                } else {
                    detector.into()
                }
            } else if self.drag_enabled {
                let detector = detector
                    .on_vertical_drag_start(drag_start)
                    .on_vertical_drag_update(drag);
                if let Some(callback) = drag_end_callback {
                    let drag_value = value.clone();
                    let drag_started = drag_started.clone();
                    detector
                        .on_vertical_drag_end(move |_| {
                            if drag_started.replace(false) {
                                callback(drag_value.get());
                            }
                        })
                        .into()
                } else {
                    detector.into()
                }
            } else {
                detector.into()
            }
        } else {
            visual
        };

        let interaction_step = self.interaction_step.unwrap_or(range.step);
        // Sliders are keyboard controls as well as pointer controls. Keep the
        // value and callback in the same retained cells used by pointer drag,
        // so arrow/Home/End/repeat events cannot diverge from mouse behavior.
        if self.enabled {
            let keyboard_value = value.clone();
            let keyboard_revision = revision.clone();
            let keyboard_callback = callback.clone();
            let keyboard_range = range;
            let keyboard_orientation = orientation;
            let focus_node = self.focus_node.clone();
            let keyboard = KeyboardListener::new(interactive)
                .focus_node(focus_node)
                .autofocus(self.autofocus)
                .on_key(move |event| {
                    if !event.state.is_down() {
                        return false;
                    }
                    let action = match &event.key {
                        KeyboardKey::Named(NamedKey::ArrowLeft)
                            if keyboard_orientation == Axis::Horizontal =>
                        {
                            Some(if rtl { 1.0 } else { -1.0 })
                        }
                        KeyboardKey::Named(NamedKey::ArrowRight)
                            if keyboard_orientation == Axis::Horizontal =>
                        {
                            Some(if rtl { -1.0 } else { 1.0 })
                        }
                        KeyboardKey::Named(NamedKey::ArrowUp)
                            if keyboard_orientation == Axis::Vertical =>
                        {
                            Some(1.0)
                        }
                        KeyboardKey::Named(NamedKey::ArrowDown)
                            if keyboard_orientation == Axis::Vertical =>
                        {
                            Some(-1.0)
                        }
                        // Across a vertical slider, right is more in every
                        // direction of text. Assistive technology doesn't
                        // come here: it has `on_increase` below.
                        KeyboardKey::Named(NamedKey::ArrowRight) => Some(1.0),
                        KeyboardKey::Named(NamedKey::ArrowLeft) => Some(-1.0),
                        KeyboardKey::Named(NamedKey::Home) => None,
                        KeyboardKey::Named(NamedKey::End) => None,
                        KeyboardKey::Character(text) if text == " " => Some(1.0),
                        _ => return false,
                    };
                    let current = keyboard_value.get();
                    let next = match &event.key {
                        KeyboardKey::Named(NamedKey::Home) => keyboard_range.min,
                        KeyboardKey::Named(NamedKey::End) => keyboard_range.max,
                        _ => {
                            keyboard_range.clamp(current + action.unwrap_or(1.0) * interaction_step)
                        }
                    };
                    if (next - current).abs() > f32::EPSILON {
                        keyboard_value.set(next);
                        keyboard_revision.set(
                            keyboard_revision
                                .get()
                                .checked_add(1)
                                .expect("revision exhausted"),
                        );
                        if let Some(callback) = &keyboard_callback {
                            callback(next);
                        }
                    }
                    true
                });
            interactive = keyboard.into();
        }
        let value_text = self
            .semantic_value
            .clone()
            .unwrap_or_else(|| range.percentage(current_value));
        let mut semantics = Semantics::new(interactive)
            .role(SemanticRole::Slider)
            .value(value_text)
            .state(SemanticState {
                enabled: self.enabled,
                focusable: self.enabled,
                numeric_value: Some(f64::from(range.clamp(current_value))),
                numeric_min: Some(f64::from(range.min)),
                numeric_max: Some(f64::from(range.max)),
                numeric_step: Some(f64::from(interaction_step)),
                ..SemanticState::default()
            });
        if self.enabled {
            semantics = semantics.action(SemanticAction::Focus);
            let increment_value = value.clone();
            let increment_revision = revision.clone();
            let increment_callback = callback.clone();
            semantics = semantics.on_increase(move || {
                let next = range.clamp(increment_value.get() + interaction_step);
                update_value(
                    &increment_value,
                    &increment_revision,
                    increment_callback.as_deref(),
                    next,
                );
            });
            let decrement_value = value;
            let decrement_revision = revision;
            let decrement_callback = callback;
            semantics = semantics.on_decrease(move || {
                let next = range.clamp(decrement_value.get() - interaction_step);
                update_value(
                    &decrement_value,
                    &decrement_revision,
                    decrement_callback.as_deref(),
                    next,
                );
            });
        }
        semantics.into()
    }
}

fn update_value(
    value: &Rc<Cell<f32>>,
    revision: &Rc<Cell<u64>>,
    callback: Option<&dyn Fn(f32)>,
    next: f32,
) {
    if (next - value.get()).abs() <= f32::EPSILON {
        return;
    }
    value.set(next);
    revision.set(revision.get().checked_add(1).expect("revision exhausted"));
    if let Some(callback) = callback {
        callback(next);
    }
}
impl From<Root> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Root) -> Self {
        let revision = value.revision.clone();
        Widget::stateful_builder(revision, move |context| {
            let theme = crate::theme::current_control_theme(context);
            value.build_in(&theme, text_direction(context))
        })
    }
}
#[derive(Clone, TypedBuilder)]
pub struct Control {
    #[builder(setter(into))]
    child: Widget,
}
impl Control {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
        }
    }
}
impl From<Control> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Control) -> Self {
        value.child
    }
}
#[derive(Clone, TypedBuilder)]
pub struct Track {
    #[builder(setter(into))]
    child: Widget,
}
impl Track {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
        }
    }
}
impl From<Track> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Track) -> Self {
        value.child
    }
}
#[derive(Clone, TypedBuilder)]
pub struct Indicator {
    #[builder(setter(into))]
    child: Widget,
}
impl Indicator {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
        }
    }
}
impl From<Indicator> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Indicator) -> Self {
        value.child
    }
}
#[derive(Clone, TypedBuilder)]
pub struct Thumb {
    #[builder(setter(into))]
    child: Widget,
}
impl Thumb {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
        }
    }
}
impl From<Thumb> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Thumb) -> Self {
        value.child
    }
}
