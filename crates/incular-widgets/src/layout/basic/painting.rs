//! Painting and placeholder layout primitives.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use incular_config::{Clip, StackFit};
use incular_core::reactivity::{DependencySource, ReactiveCell};
use incular_core::{Color, Offset, Size, ValueKey, finite_non_negative};
use incular_rendering::{Canvas, DisplayList, Path, PictureCacheHints, Stroke};
use typed_builder::TypedBuilder;

use super::SizedBox;
use crate::painting_effects::PainterDelegate;
use crate::{Positioned, Stack, Widget, WidgetKind, macros::widget_from_kind};

/// A fixed fill or a live color read directly when a ColoredBox paints.
/// Use [`ColoredBox::bound`] with a `Signal<Color>` to avoid rebuilding.
#[derive(Clone)]
pub struct BoxColor(ColorValue);

#[derive(Clone)]
enum ColorValue {
    Fixed(Color),
    Live(Rc<dyn AsRef<ReactiveCell<Color>>>),
}

impl BoxColor {
    /// Adapts a shared cell whose source notifies after its color changes.
    /// The owner must always return the same cell.
    #[must_use]
    pub fn live(owner: Rc<dyn AsRef<ReactiveCell<Color>>>) -> Self {
        Self(ColorValue::Live(owner))
    }

    /// Returns the latest fill without registering a build dependency.
    #[must_use]
    pub fn current(&self) -> Color {
        match &self.0 {
            ColorValue::Fixed(color) => *color,
            ColorValue::Live(owner) => *owner.as_ref().as_ref().borrow(),
        }
    }

    pub(crate) fn repaint_source(&self) -> Option<DependencySource> {
        match &self.0 {
            ColorValue::Fixed(_) => None,
            ColorValue::Live(owner) => Some(owner.as_ref().as_ref().source().clone()),
        }
    }
}

impl From<Color> for BoxColor {
    fn from(color: Color) -> Self {
        Self(ColorValue::Fixed(color))
    }
}

impl PartialEq for BoxColor {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (ColorValue::Fixed(a), ColorValue::Fixed(b)) => a == b,
            // Equal pixels do not mean equal subscriptions.
            (ColorValue::Live(a), ColorValue::Live(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl std::fmt::Debug for BoxColor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.current().fmt(f)
    }
}

/// Paints a solid background color behind a child widget.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct ColoredBox {
    #[builder(setter(transform = |color: impl Into<Color>| BoxColor::from(color.into())))]
    color: BoxColor,
    #[builder(default = true)]
    is_anti_alias: bool,
    #[builder(default, setter(strip_option, into))]
    pub(super) child: Option<Widget>,
}

impl ColoredBox {
    /// Creates a ColoredBox wrapping a child with a background color.
    #[must_use]
    pub fn new(color: Color, child: impl Into<Widget>) -> Self {
        Self::empty(color).child(child)
    }

    /// Creates a colored box without a child. Its size is the incoming minimum.
    #[must_use]
    pub fn empty(color: Color) -> Self {
        Self::bound(color)
    }

    /// Binds the background directly to a signal, e.g. `ColoredBox::bound(&fill).child(content)`.
    /// Unlike `ColoredBox::new(fill.get(), content)`, this does not subscribe the
    /// surrounding builder. Changes repaint the mounted fill without relayout.
    /// Calling [`Self::color`] replaces this binding with a fixed color.
    #[must_use]
    pub fn bound(color: impl Into<BoxColor>) -> Self {
        Self {
            color: color.into(),
            is_anti_alias: true,
            child: None,
        }
    }

    /// Uses fractional edge coverage, including under affine transforms.
    /// Enabled by default; disable to avoid seams between adjoining boxes.
    #[must_use]
    pub fn is_anti_alias(mut self, enabled: bool) -> Self {
        self.is_anti_alias = enabled;
        self
    }

    /// Sets the background color.
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = color.into();
        self
    }

    /// Sets the child widget.
    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }
}

widget_from_kind!(ColoredBox => Colored { color, is_anti_alias, child });

/// Isolates display list painting and caching into a dedicated layer.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct RepaintBoundary {
    #[builder(setter(into))]
    child: Widget,
    #[builder(default, setter(strip_option))]
    enabled: Option<bool>,
}

impl RepaintBoundary {
    /// Creates a RepaintBoundary.
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            enabled: None,
        }
    }

    /// Dynamically controls paint isolation without replacing this widget
    /// or its child. Ordinary boundaries are always enabled.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = Some(enabled);
        self
    }
}

impl From<RepaintBoundary> for Widget {
    fn from(value: RepaintBoundary) -> Self {
        Widget::repaint_boundary_with(value.child, value.enabled, None)
    }
}

/// Cache hints require a background or foreground custom painter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("CustomPaint requires a painter or foreground painter when a raster-cache hint is set.")]
pub struct CustomPaintCacheHintError;

/// Paints a custom painter or an explicit [`DisplayList`].
///
/// As Flutter's `CustomPaint`, the painter paints before the child and the
/// foreground painter after it. Without a child the preferred size applies
/// (or the constraints' biggest size after [`Self::fill_to_constraints`]);
/// with a child the size is the child's. Unless overridden by the painter,
/// the foreground passes hits through and the background accepts them.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct CustomPaint {
    #[builder(default = Some(Size::ZERO))]
    size: Option<Size>,
    display_list: DisplayList,
    #[builder(default, setter(strip_option))]
    painter: Option<PainterDelegate>,
    #[builder(default, setter(strip_option))]
    foreground_painter: Option<PainterDelegate>,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl CustomPaint {
    /// Creates a CustomPaint widget.
    #[must_use]
    pub fn new(size: Size, display_list: DisplayList) -> Self {
        Self {
            size: Some(size),
            display_list,
            painter: None,
            foreground_painter: None,
            child: None,
        }
    }

    /// Creates a CustomPaint widget from a custom painter at a fixed size.
    /// The painter runs at paint time with the laid-out size.
    #[must_use]
    pub fn from_painter(size: Size, painter: impl crate::CustomPainter + 'static) -> Self {
        Self::new(size, DisplayList::default()).painter(painter)
    }

    /// Creates a CustomPaint widget from a painter that fills the constraints,
    /// Flutter's `Size.infinite` preferred size.
    #[must_use]
    pub fn from_painter_filling(painter: impl crate::CustomPainter + 'static) -> Self {
        Self::from_painter(Size::ZERO, painter).fill_to_constraints()
    }

    /// Sets the painter that paints behind the child.
    #[must_use]
    pub fn painter(mut self, painter: impl crate::CustomPainter + 'static) -> Self {
        self.painter = Some(PainterDelegate::new(painter));
        self
    }

    /// Sets the painter that paints over the child.
    #[must_use]
    pub fn foreground_painter(mut self, painter: impl crate::CustomPainter + 'static) -> Self {
        self.foreground_painter = Some(PainterDelegate::new(painter));
        self
    }

    /// Attaches advisory cache flags to the painter's retained picture.
    /// Neither flag forces rasterization. Configure the painter first;
    /// any non-default hint without one is invalid.
    pub fn with_raster_cache_hints(
        mut self,
        hints: PictureCacheHints,
    ) -> Result<Self, CustomPaintCacheHintError> {
        if hints != PictureCacheHints::NONE
            && self.painter.is_none()
            && self.foreground_painter.is_none()
        {
            return Err(CustomPaintCacheHintError);
        }
        self.display_list.set_picture_cache_hints(hints);
        Ok(self)
    }

    /// Sets the child widget, which determines the size.
    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    /// Sets the preferred size used when there is no child.
    #[must_use]
    pub fn preferred_size(mut self, size: Size) -> Self {
        self.size = Some(size);
        self
    }

    /// Fills the constraints when there is no child (Flutter `Size.infinite`).
    #[must_use]
    pub fn fill_to_constraints(mut self) -> Self {
        self.size = None;
        self
    }
}

// The child keeps its own key, if any. Private keys keep optional paint
// and semantics siblings from shifting an unkeyed child's retained slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum CustomPaintSlot {
    Background,
    BackgroundRegions,
    Foreground,
    ForegroundRegions,
}

impl From<CustomPaint> for Widget {
    fn from(value: CustomPaint) -> Self {
        let background_semantics = value
            .painter
            .as_ref()
            .filter(|painter| painter.semantics_builder().is_some());
        let foreground_semantics = value
            .foreground_painter
            .as_ref()
            .filter(|painter| painter.semantics_builder().is_some());
        let has_regions = background_semantics.is_some() || foreground_semantics.is_some();
        if let (Some(background), Some(foreground)) = (&value.painter, &value.foreground_painter)
            && (has_regions || value.child.is_some())
        {
            let painters = [background.clone(), foreground.clone()];
            return Widget::mount_scoped_builder(
                |_| SharedPainterRegions::default(),
                move |state, _| {
                    // Keep the same outer owner when the first or last
                    // callback changes, with no region slots when empty.
                    if !has_regions {
                        state.0.borrow_mut().take();
                        return value.clone().with_painter_regions(None, None);
                    }
                    let [background, foreground] = std::array::from_fn(|slot| {
                        let state = state.clone();
                        let painters = painters.clone();
                        Some(
                            Positioned::fill(crate::LayoutBuilder::new(
                                move |context, constraints| {
                                    state.regions(
                                        &painters,
                                        constraints.biggest(),
                                        slot,
                                        context.painter_semantics_epoch(),
                                    )
                                },
                            ))
                            .into(),
                        )
                    });
                    value.clone().with_painter_regions(background, foreground)
                },
            );
        }
        let background = background_semantics
            .cloned()
            .map(|p| semantics_layer(p, false));
        let foreground = foreground_semantics
            .cloned()
            .map(|p| semantics_layer(p, true));
        value.with_painter_regions(background, foreground)
    }
}

impl CustomPaint {
    fn with_painter_regions(
        self,
        background_semantics: Option<Widget>,
        foreground_semantics: Option<Widget>,
    ) -> Widget {
        let CustomPaint {
            size,
            display_list,
            painter,
            foreground_painter,
            child,
        } = self;
        if child.is_none() && foreground_painter.is_none() && background_semantics.is_none() {
            return Widget::from_kind(WidgetKind::CustomPaint {
                size,
                display_list,
                tight_bounds: None,
                painter,
                foreground: false,
            });
        }
        // Stack siblings keep Flutter's order: painter, child, foreground.
        // Painter regions sit with their painter, so semantic order is
        // background regions, child, foreground regions
        // (`RenderCustomPaint.assembleSemanticsNode`).
        // The painter layers fill the stack, which takes the child's size.
        let cache_hints = display_list.picture_cache_hints();
        let layer = |painter: Option<PainterDelegate>,
                     mut display_list: DisplayList,
                     foreground: bool|
         -> Widget {
            if painter.is_some() {
                display_list.set_picture_cache_hints(cache_hints);
            } else {
                display_list.set_picture_cache_hints(PictureCacheHints::NONE);
            }
            let slot = if foreground {
                CustomPaintSlot::Foreground
            } else {
                CustomPaintSlot::Background
            };
            Widget::from(Positioned::fill(Widget::from_kind(
                WidgetKind::CustomPaint {
                    size: None,
                    display_list,
                    tight_bounds: None,
                    painter,
                    foreground,
                },
            )))
            .with_key(ValueKey::new(slot))
        };
        let has_child = child.is_some();
        // RenderCustomPaint introduces one accessibility boundary only when
        // at least one of its painters supplies regions.
        let has_region_boundary = background_semantics.is_some() || foreground_semantics.is_some();
        let mut children: Vec<Widget> = Vec::new();
        if painter.is_some() || !display_list.is_empty() {
            children.push(layer(painter, display_list, false));
        }
        children
            .extend(background_semantics.map(|regions| {
                regions.with_key(ValueKey::new(CustomPaintSlot::BackgroundRegions))
            }));
        children.extend(child);
        if let Some(foreground) = foreground_painter {
            children.push(layer(Some(foreground), DisplayList::default(), true));
        }
        children
            .extend(foreground_semantics.map(|regions| {
                regions.with_key(ValueKey::new(CustomPaintSlot::ForegroundRegions))
            }));
        let stack: Widget = Stack::new(children)
            .fit(StackFit::Passthrough)
            .clip_behavior(Clip::None)
            .into();
        let stack = if has_region_boundary {
            use incular_semantics::{SemanticRole, SemanticState};
            // The retained stack owns the annotation. Adding or removing
            // the boundary must not wrap or replace the child's element.
            stack
                .semantics(
                    crate::ExplicitSemantics::new(SemanticRole::GenericContainer).state(
                        SemanticState {
                            container: true,
                            explicit_child_nodes: true,
                            ..Default::default()
                        },
                    ),
                )
                .with_semantic_child_order()
        } else {
            stack
        };
        match size {
            Some(size) if !has_child => SizedBox::new()
                .width(size.width)
                .height(size.height)
                .child(stack)
                .into(),
            _ => stack,
        }
    }
}

/// A placeholder box with cross lines and fallback sizing.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct Placeholder {
    #[builder(default = Color::rgba(69, 90, 100, 255))]
    color: Color,
    #[builder(default = 2.0, setter(transform = |width: f32| finite_non_negative(width)))]
    stroke_width: f32,
    #[builder(default = 400.0, setter(transform = |width: f32| width.max(0.0)))]
    fallback_width: f32,
    #[builder(default = 400.0, setter(transform = |height: f32| height.max(0.0)))]
    fallback_height: f32,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl Default for Placeholder {
    fn default() -> Self {
        Self::new()
    }
}

impl Placeholder {
    #[must_use]
    pub fn new() -> Self {
        Self {
            color: Color::rgba(69, 90, 100, 255),
            stroke_width: 2.0,
            fallback_width: 400.0,
            fallback_height: 400.0,
            child: None,
        }
    }

    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Sets the stroke width in logical pixels. Zero draws a device hairline.
    #[must_use]
    pub fn stroke_width(mut self, width: f32) -> Self {
        self.stroke_width = finite_non_negative(width);
        self
    }

    #[must_use]
    pub fn fallback_width(mut self, width: f32) -> Self {
        self.fallback_width = width.max(0.0);
        self
    }

    #[must_use]
    pub fn fallback_height(mut self, height: f32) -> Self {
        self.fallback_height = height.max(0.0);
        self
    }

    /// Paints the outline behind a child without blocking its hit targets.
    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }
}

/// Strokes the outline rectangle and both diagonals, as Flutter's
/// `_PlaceholderPainter` does, with the placeholder's stroke width.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PlaceholderPainter {
    color: Color,
    stroke_width: f32,
}

impl crate::CustomPainter for PlaceholderPainter {
    fn paint(&self, size: Size) -> DisplayList {
        let top_left = Offset::ZERO;
        let top_right = Offset::new(size.width, 0.0);
        let bottom_right = Offset::new(size.width, size.height);
        let bottom_left = Offset::new(0.0, size.height);
        let mut lines = Path::builder();
        lines
            .move_to(top_left)
            .line_to(top_right)
            .line_to(bottom_right)
            .line_to(bottom_left)
            .close();
        lines.move_to(top_right).line_to(bottom_left);
        lines.move_to(top_left).line_to(bottom_right);
        let mut canvas = Canvas::default();
        canvas.stroke_path(
            Arc::new(lines.build()),
            self.color,
            Stroke {
                width: self.stroke_width,
                ..Stroke::default()
            },
        );
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }

    fn hit_test(&self, _position: Offset) -> Option<bool> {
        Some(false)
    }
}

impl From<Placeholder> for Widget {
    fn from(value: Placeholder) -> Self {
        let painter = PlaceholderPainter {
            color: value.color,
            stroke_width: value.stroke_width,
        };
        let paint = CustomPaint::from_painter_filling(painter);
        let paint = if let Some(child) = value.child {
            paint.child(child)
        } else {
            paint
        };
        Widget::from_kind(WidgetKind::Placeholder {
            max_width: value.fallback_width,
            max_height: value.fallback_height,
            child: Some(paint.into()),
        })
    }
}

/// Saved separately from the painter's display list. Repainting does
/// not rebuild semantic regions; a change in size always does.
/// Revision, size, semantics flag, delegate and child of the last regions.
type PainterRegions = (u64, Size, bool, PainterDelegate, Widget);

#[derive(Default)]
struct PainterRegionsState(RefCell<Option<PainterRegions>>);

impl crate::tree::RetainedState for PainterRegionsState {
    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

fn semantics_layer(painter: PainterDelegate, foreground: bool) -> Widget {
    // These generated regions use empty boxes and cannot claim a pointer.
    // IgnorePointer would also strip their real semantic callbacks.
    Positioned::fill(Widget::mount_scoped_layout_builder(
        |_| PainterRegionsState::default(),
        move |state, context, constraints| {
            let mut cached = state.0.borrow_mut();
            let Some(epoch) = context.painter_semantics_epoch() else {
                cached.take();
                return SizedBox::shrink().into();
            };
            let size = constraints.biggest();
            if let Some((old_epoch, old_size, old_foreground, old, regions)) = cached.as_mut() {
                let same_role = *old_foreground == foreground;
                let refresh =
                    !same_role || *old != painter && painter.should_rebuild_semantics_over(old);
                if !refresh && *old_epoch == epoch && *old_size == size {
                    // Flutter compares against the actual replacement next
                    // time, even when it elects to keep the old regions.
                    *old = painter.clone();
                    return regions.clone();
                }
            }
            let regions = build_painter_regions(&painter, size);
            *cached = Some((epoch, size, foreground, painter.clone(), regions.clone()));
            regions
        },
        true,
    ))
    .into()
}

/// One layout-size-dependent semantic configuration for both painters.
/// Both positioned slots consult it, so changing either delegate can
/// refresh the pair without running either region builder twice.
#[derive(Default)]
struct SharedPainterRegions(RefCell<Option<SharedPainterRegionsCache>>);

struct SharedPainterRegionsCache {
    epoch: u64,
    size: Size,
    painters: [PainterDelegate; 2],
    regions: [Widget; 2],
}

impl crate::tree::RetainedState for SharedPainterRegions {
    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

impl SharedPainterRegions {
    fn regions(
        &self,
        painters: &[PainterDelegate; 2],
        size: Size,
        slot: usize,
        epoch: Option<u64>,
    ) -> Widget {
        let mut cache = self.0.borrow_mut();
        let Some(epoch) = epoch else {
            cache.take();
            return SizedBox::shrink().into();
        };
        if let Some(cached) = cache.as_mut() {
            let mut refresh = cached.epoch != epoch || cached.size != size;
            for (next, previous) in painters.iter().zip(&cached.painters) {
                if next != previous {
                    // Ask every changed delegate, even if the other one
                    // already requested a refresh.
                    refresh |= next.should_rebuild_semantics_over(previous);
                }
            }
            if !refresh {
                cached.painters.clone_from(painters);
                return cached.regions[slot].clone();
            }
        }
        let regions = painters
            .each_ref()
            .map(|painter| build_painter_regions(painter, size));
        let result = regions[slot].clone();
        *cache = Some(SharedPainterRegionsCache {
            epoch,
            size,
            painters: painters.clone(),
            regions,
        });
        result
    }
}

fn build_painter_regions(painter: &PainterDelegate, size: Size) -> Widget {
    let regions = painter
        .semantics_builder()
        .into_iter()
        .flat_map(|builder| builder(size))
        .map(|region| {
            let (rect, key, semantics) = region.into_parts();
            let node: Widget = Positioned::new(semantics.with_child(SizedBox::new()))
                .left(rect.origin.x)
                .top(rect.origin.y)
                .width(rect.size.width.max(0.))
                .height(rect.size.height.max(0.))
                .into();
            match key {
                Some(key) => node.with_key(key),
                None => node,
            }
        });
    Stack::new(regions).clip_behavior(Clip::None).into()
}
