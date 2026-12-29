//! Flutter's `CarouselView` and `CarouselController`
//! (`material/carousel.dart`): a horizontally scrolling list of clipped,
//! tappable items that shrink at the edges of the viewport.

use std::{rc::Rc, time::Duration};

use incular_animation::Curve;
use incular_config::{Axis, EdgeInsets};
use incular_core::Color;
use incular_scroll::ScrollPhysics;
use incular_widgets::{
    BuildContext, Builder, ClipRRect, Container, Directionality, LayoutBuilder, ListView, Padding,
    ScrollController, SizedBox, Stack, StackFit, TextDirection, Widget,
};

use super::theme_of;
use crate::surfaces::{InkSurface, overlay_ink};

/// Flutter's `CarouselController`: a scroll controller that moves by items.
#[derive(Clone, Default)]
pub struct CarouselController {
    scroll: ScrollController,
    item_extent: Rc<std::cell::Cell<f32>>,
}

impl CarouselController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn scroll_controller(&self) -> &ScrollController {
        &self.scroll
    }

    /// Shows the item at `index` at the leading edge.
    pub fn jump_to_item(&self, index: usize) -> bool {
        self.scroll.jump_to(index as f32 * self.item_extent.get())
    }

    /// Scrolls until the item at `index` is at the leading edge. Flutter's
    /// defaults are 300 ms and [`Curve::Ease`].
    pub fn animate_to_item(&self, index: usize, duration: Duration, curve: Curve) {
        let offset = index as f32 * self.item_extent.get();
        self.scroll.animate_to(offset, duration, curve);
    }
}

/// Flutter's `CarouselView`: items `item_extent` wide, each padded by 4 and
/// clipped to a 28 radius, the Material 3 defaults. The first and the last
/// visible item shrink to the space they have, down to
/// [`shrink_extent`](Self::shrink_extent), and then scroll away.
#[derive(Clone)]
pub struct CarouselView {
    children: Vec<Widget>,
    item_extent: f32,
    shrink_extent: f32,
    padding: EdgeInsets,
    background_color: Option<Color>,
    radius: f32,
    item_snapping: bool,
    scroll_direction: Axis,
    controller: CarouselController,
    on_tap: Option<Rc<dyn Fn(usize)>>,
}

impl CarouselView {
    #[must_use]
    pub fn new(item_extent: f32, children: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        Self {
            children: children.into_iter().map(Into::into).collect(),
            item_extent: item_extent.max(0.),
            shrink_extent: 0.,
            padding: EdgeInsets::all(4.),
            background_color: None,
            radius: 28.,
            item_snapping: false,
            scroll_direction: Axis::Horizontal,
            controller: CarouselController::new(),
            on_tap: None,
        }
    }

    /// The smallest extent an item shrinks to at the edges, 0 by default. An
    /// item that is this small scrolls out of the viewport.
    #[must_use]
    pub fn shrink_extent(mut self, extent: f32) -> Self {
        self.shrink_extent = extent.max(0.);
        self
    }

    #[must_use]
    pub fn padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = padding;
        self
    }

    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    #[must_use]
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// Whether a scroll comes to rest with an item at the leading edge.
    #[must_use]
    pub fn item_snapping(mut self, snapping: bool) -> Self {
        self.item_snapping = snapping;
        self
    }

    #[must_use]
    pub fn scroll_direction(mut self, direction: Axis) -> Self {
        self.scroll_direction = direction;
        self
    }

    #[must_use]
    pub fn controller(mut self, controller: CarouselController) -> Self {
        self.controller = controller;
        self
    }

    #[must_use]
    pub fn on_tap(mut self, callback: impl Fn(usize) + 'static) -> Self {
        self.on_tap = Some(Rc::new(callback));
        self
    }
}

impl CarouselView {
    /// The item at `index`, in a slot of `extent` that scrolls as a whole.
    /// Within it the item takes the place Flutter's sliver gives it.
    fn item(&self, context: &BuildContext<'_>, index: usize, sizes: &ItemSizes) -> Widget {
        let theme = theme_of(context);
        let scheme = &theme.core().color_scheme;
        let background = self.background_color.unwrap_or(scheme.surface);
        let (child, on_tap) = (self.children[index].clone(), self.on_tap.clone());
        // The ink is on the child, which may be a picture.
        let surface = InkSurface {
            style: overlay_ink(&theme, scheme.on_surface, [0.08, 0.1, 0.1]),
            enabled: true,
            on_tap: Some(Rc::new(move || {
                if let Some(on_tap) = &on_tap {
                    on_tap(index);
                }
            })),
            content: SizedBox::expand().into(),
        }
        .build(
            move |ink| {
                let child = Container::new().color(background).child(child.clone());
                Stack::new([child.into(), ink]).fit(StackFit::Expand).into()
            },
            |surface| surface,
        );
        let item: Widget = Container::new()
            .padding(self.padding)
            .child(ClipRRect::new(self.radius, surface))
            .into();
        let horizontal = self.scroll_direction == Axis::Horizontal;
        let from_right = horizontal && Directionality::of(context) == TextDirection::Rtl;
        let (sizes, scroll) = (*sizes, self.controller.scroll.clone());
        // Reads the offset, so scrolling rebuilds this much of each item.
        Builder::new(move |_| {
            let (before, extent) = sizes.place(index, scroll.offset());
            let after = (sizes.extent - before - extent).max(0.);
            let none = EdgeInsets::zero();
            let insets = match (horizontal, from_right) {
                (true, false) => EdgeInsets {
                    left: before,
                    right: after,
                    ..none
                },
                (true, true) => EdgeInsets {
                    left: after,
                    right: before,
                    ..none
                },
                (false, _) => EdgeInsets {
                    top: before,
                    bottom: after,
                    ..none
                },
            };
            Padding::new(insets, item.clone()).into()
        })
        .into()
    }
}

/// The lengths along the scroll axis that place the items.
#[derive(Clone, Copy)]
struct ItemSizes {
    extent: f32,
    shrink_extent: f32,
    viewport: f32,
}

impl ItemSizes {
    /// Where item `index` starts in its slot, and its extent, as in Flutter's
    /// `_RenderSliverFixedExtentCarousel`.
    fn place(&self, index: usize, offset: f32) -> (f32, f32) {
        let full = self.extent;
        if full <= 0. || !self.viewport.is_finite() {
            return (0., full);
        }
        // Scrolled past the start, the content begins inside the viewport.
        let visible = (self.viewport + offset.min(0.)).max(0.);
        let offset = offset.max(0.);
        let smallest = (visible % full).max(self.shrink_extent).min(full);
        let first = (offset / full).floor();
        let position = index as f32;
        if position == first {
            let extent = full - (offset - first * full);
            return if extent <= smallest {
                (full - smallest, smallest)
            } else {
                (offset - first * full, extent)
            };
        }
        let end = offset + visible;
        let last = (end / full - 1. - 1e-3).ceil().max(0.);
        if position == last {
            return (0., (end - full * position).clamp(smallest, full));
        }
        (0., full)
    }
}

impl From<CarouselView> for Widget {
    fn from(view: CarouselView) -> Self {
        LayoutBuilder::new(move |_, constraints| {
            let viewport = match view.scroll_direction {
                Axis::Horizontal => constraints.max_width(),
                Axis::Vertical => constraints.max_height(),
            };
            let extent = view.item_extent.min(viewport);
            let sizes = ItemSizes {
                extent,
                shrink_extent: view.shrink_extent.min(extent),
                viewport,
            };
            view.controller.item_extent.set(extent);
            let mut list = ListView::builder(view.children.len(), {
                let view = view.clone();
                move |index| {
                    let view = view.clone();
                    Builder::new(move |context| view.item(context, index, &sizes))
                }
            })
            .item_extent(extent)
            .scroll_direction(view.scroll_direction)
            .controller(view.controller.scroll.clone());
            if view.item_snapping {
                list = list.physics(ScrollPhysics::clamping().page_snapping(extent));
            }
            list.into()
        })
        .into()
    }
}
