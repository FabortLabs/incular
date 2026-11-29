//! Shared retained paint scopes attached to one or more sliver boxes.

use std::{
    any::Any,
    cell::RefCell,
    sync::atomic::{AtomicU64, Ordering},
};

use incular_animation::DoubleAnimation;
use incular_core::{Offset, Rect};
use incular_rendering::flutter_layer_opacity;

use super::layout::SingleInnerSliver;
use super::sliver_clip::SliverClipPlacement;
use super::{
    RenderSliver, ShowOnScreen, SliverChildId, SliverConstraints, SliverLayout,
    SliverScrollDependency,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SliverLayerKey {
    Clip(u64),
    Opacity(u64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SliverOpacityPlacement {
    key: u64,
    pub(crate) alpha: f32,
    always_include_semantics: bool,
}

impl SliverOpacityPlacement {
    pub(super) fn new(opacity: f32, always_include_semantics: bool) -> Self {
        static KEYS: AtomicU64 = AtomicU64::new(1);
        Self {
            key: KEYS.fetch_add(1, Ordering::Relaxed),
            alpha: flutter_layer_opacity(opacity),
            always_include_semantics,
        }
    }

    pub(super) fn with_opacity(self, opacity: f32) -> Self {
        Self {
            alpha: flutter_layer_opacity(opacity),
            ..self
        }
    }

    pub(super) fn retain_key(&mut self, previous: Self) {
        self.key = previous.key;
    }

    pub(super) fn apply(self, layout: &mut SliverLayout) {
        for child in &mut layout.children {
            child.widget = child
                .widget
                .clone()
                .with_sliver_layer(SliverLayerPlacement::Opacity(self));
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SliverLayerPlacement {
    Clip(SliverClipPlacement),
    Opacity(SliverOpacityPlacement),
}

impl SliverLayerPlacement {
    pub(crate) fn key(&self) -> SliverLayerKey {
        match self {
            Self::Clip(clip) => SliverLayerKey::Clip(clip.key),
            Self::Opacity(opacity) => SliverLayerKey::Opacity(opacity.key),
        }
    }

    pub(crate) fn in_parent_space(&self, origin: Offset) -> Self {
        match self {
            Self::Clip(clip) => Self::Clip(clip.in_parent_space(origin)),
            Self::Opacity(opacity) => Self::Opacity(*opacity),
        }
    }

    pub(crate) fn dependency(&self) -> Option<incular_core::reactivity::DependencySource> {
        match self {
            Self::Clip(clip) => clip.dependency(),
            Self::Opacity(_) => None,
        }
    }

    pub(crate) fn approximate_clip(&self) -> Option<Rect> {
        match self {
            Self::Clip(clip) => Some(clip.approximate_rect()),
            Self::Opacity(_) => None,
        }
    }

    pub(crate) fn hit_clip(&self) -> Option<&SliverClipPlacement> {
        match self {
            Self::Clip(clip) => Some(clip),
            Self::Opacity(_) => None,
        }
    }

    pub(crate) fn contains(&self, point: Offset) -> bool {
        match self {
            Self::Clip(clip) => super::sliver_clip::shape_contains(&clip.resolved_shape(), point),
            Self::Opacity(_) => true,
        }
    }

    pub(crate) fn hides_paint(&self) -> bool {
        matches!(self, Self::Opacity(opacity) if opacity.alpha == 0.)
    }

    pub(crate) fn hides_semantics(&self) -> bool {
        matches!(self, Self::Opacity(opacity) if opacity.alpha == 0. && !opacity.always_include_semantics)
    }
}

pub(super) struct OpacityRenderSliver {
    inner: RefCell<Box<dyn RenderSliver>>,
    placement: SliverOpacityPlacement,
    animation: Option<DoubleAnimation>,
}

impl OpacityRenderSliver {
    pub(super) fn new(
        inner: Box<dyn RenderSliver>,
        opacity: f32,
        always_include_semantics: bool,
    ) -> Self {
        Self {
            inner: RefCell::new(inner),
            placement: SliverOpacityPlacement::new(opacity, always_include_semantics),
            animation: None,
        }
    }

    pub(super) fn animated(
        inner: Box<dyn RenderSliver>,
        animation: DoubleAnimation,
        always_include_semantics: bool,
    ) -> Self {
        let mut sliver = Self::new(inner, animation.value(), always_include_semantics);
        sliver.animation = Some(animation);
        sliver
    }
}

impl RenderSliver for OpacityRenderSliver {
    fn append_padding_hit_path(
        &self,
        child: SliverChildId,
        path: &mut Vec<super::SliverPaddingExtents>,
    ) {
        if let Ok(inner) = self.inner.try_borrow() {
            inner.append_padding_hit_path(child, path);
        }
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let mut layout = self.inner.get_mut().perform_layout(constraints);
        if let Some(animation) = &self.animation {
            self.placement = self.placement.with_opacity(animation.value());
        }
        self.placement.apply(&mut layout);
        layout
    }

    fn reported_cross_axis_extent(&self) -> Option<f32> {
        self.inner.borrow().reported_cross_axis_extent()
    }

    fn semantic_annotation_metadata(
        &self,
    ) -> Option<incular_semantics::SemanticAnnotationMetadata> {
        self.inner.borrow().semantic_annotation_metadata()
    }

    fn child_count(&self) -> Option<usize> {
        self.inner.borrow().child_count()
    }

    fn reveal_child(
        &mut self,
        child: SliverChildId,
        rect: Rect,
        options: &ShowOnScreen,
    ) -> Option<Rect> {
        self.inner.get_mut().reveal_child(child, rect, options)
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        self.inner.borrow().scroll_layout_dependency()
    }

    fn invalidate_child_measurement(&mut self, child: SliverChildId) {
        self.inner.get_mut().invalidate_child_measurement(child);
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        self.inner.get_mut().set_child_extent(child, extent)
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        self.inner
            .get_mut()
            .update_child_retention(child, grid_tile, source, keep_alive)
    }

    fn revision(&self) -> u64 {
        self.inner.borrow().revision()
    }

    fn tick(&mut self, now: incular_core::time::Instant) -> bool {
        let inner = self.inner.get_mut().tick(now);
        let Some(animation) = &self.animation else {
            return inner;
        };
        for controller in animation.controllers() {
            controller.tick(now);
        }
        let next = self.placement.with_opacity(animation.value());
        let changed = next.alpha != self.placement.alpha;
        self.placement = next;
        inner || changed
    }

    fn is_animating(&self) -> bool {
        self.inner.borrow().is_animating()
            || self
                .animation
                .as_ref()
                .is_some_and(DoubleAnimation::is_animating)
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.inner.get_mut().set_reduced_motion(reduced);
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

impl SingleInnerSliver for OpacityRenderSliver {
    fn adopt_outer_state(&mut self, old: &mut Self) {
        self.placement.retain_key(old.placement);
    }

    fn inner_cell(&mut self) -> &RefCell<Box<dyn RenderSliver>> {
        &self.inner
    }
}
