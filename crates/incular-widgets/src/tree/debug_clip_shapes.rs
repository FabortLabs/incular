//! Debug-only paint for explicit clipping render proxies.

use super::*;
use crate::{OvalBorder, ShapeBorder};
use incular_rendering::{
    GradientStop, GradientStops, LayerKind, LinearGradient, Path, Stroke, TileMode,
};
use incular_text::TextLayoutOptions;
use std::sync::LazyLock;

const INK: Color = Color::rgba(255, 0, 255, 255);
const LABEL_SIZE: f32 = 14.;

static OUTLINE: LazyLock<Brush> = LazyLock::new(|| {
    let mut gradient = LinearGradient::new(
        Offset::ZERO,
        Offset::new(10., 10.),
        GradientStops::new(vec![
            GradientStop {
                offset: 0.25,
                color: Color::TRANSPARENT,
            },
            GradientStop {
                offset: 0.25,
                color: INK,
            },
            GradientStop {
                offset: 0.75,
                color: INK,
            },
            GradientStop {
                offset: 0.75,
                color: Color::TRANSPARENT,
            },
        ]),
    );
    gradient.tile_mode = TileMode::Repeated;
    Brush::LinearGradient(gradient)
});

enum LabelPlacement {
    Left(f32),
    CenteredAbove(f32),
    Origin,
}

pub(super) struct DebugClipOutline {
    path: Arc<Path>,
    label: LabelPlacement,
}

pub(super) fn is_debug_clip_proxy(kind: &RenderKind) -> bool {
    matches!(
        kind,
        RenderKind::ClipRect { .. }
            | RenderKind::ClipRRect { .. }
            | RenderKind::ClipOval { .. }
            | RenderKind::ClipPath { .. }
    )
}

impl WidgetTree {
    pub(super) fn invalidate_debug_clip_shapes(&mut self) {
        let proxies: Vec<_> = self
            .renders
            .iter()
            .filter_map(|(key, node)| {
                is_debug_clip_proxy(node.object.kind()).then_some(RenderObjectId(key))
            })
            .collect();
        for id in proxies {
            self.invalidate_debug_clip_shape(id);
        }
    }

    pub(super) fn invalidate_debug_clip_shape(&mut self, id: RenderObjectId) {
        if let Some(node) = self.renders.get_mut(id.0) {
            node.dirty.insert(DirtyFlags::PAINT);
            self.propagate_subtree_paint(id);
        }
    }

    pub(super) fn debug_clip_outline(&self, id: RenderObjectId) -> Option<DebugClipOutline> {
        let node = self.renders.get(id.0)?;
        if !self.debug_paint_clip_shapes
            || node.children.is_empty()
            || !is_debug_clip_proxy(node.object.kind())
        {
            return None;
        }
        // Read the same geometry as the paint layer without invoking a
        // custom clipper a second time. Clip.none has no clip attachment.
        let (kind, _) = self.compositor.layer(node.object.layers.clip()?)?;
        let (path, label) = match kind {
            LayerKind::ClipRect { rect, .. } => {
                let mut path = Path::builder();
                path.rounded_rect(*rect, CornerRadii::ZERO);
                (
                    Arc::new(path.build()),
                    LabelPlacement::Left(rect.size.width / 8.),
                )
            }
            LayerKind::ClipRRect { rrect, .. } => {
                let mut path = Path::builder();
                path.rounded_rect(rrect.rect, rrect.radii);
                (
                    Arc::new(path.build()),
                    LabelPlacement::Left(rrect.radii.top_left),
                )
            }
            LayerKind::ClipOval { rect, .. } => (
                Arc::new(OvalBorder::new(crate::BorderSide::NONE).outer_path(*rect)),
                LabelPlacement::CenteredAbove(rect.size.width),
            ),
            LayerKind::ClipPath { path, .. } | LayerKind::ClipRSuperellipse { path, .. } => {
                let label = match node.object.kind() {
                    RenderKind::ClipRRect { radius, .. } => LabelPlacement::Left(radius.top_left.x),
                    _ => LabelPlacement::Origin,
                };
                (path.clone(), label)
            }
            _ => return None,
        };
        Some(DebugClipOutline { path, label })
    }

    pub(super) fn paint_debug_clip_shape(
        &mut self,
        outline: DebugClipOutline,
        output: &mut DisplayList,
    ) -> Rect {
        let style = TextStyle::new().font_size(LABEL_SIZE).color(INK);
        let text = self.text_engine.get_mut().layout_with_options(
            "✂",
            &style,
            TextLayoutOptions::new(None, incular_text::TextAlign::Start)
                .text_direction(TextDirection::Rtl),
        );
        output.push(PaintCommand::StrokePath {
            path: outline.path,
            brush: OUTLINE.clone(),
            stroke: Stroke {
                width: 2.,
                ..Default::default()
            },
        });
        let origin = match outline.label {
            LabelPlacement::Left(x) => Offset::new(x, -1.1 * LABEL_SIZE),
            LabelPlacement::CenteredAbove(width) => {
                Offset::new((width - text.metrics.size.width) / 2., -1.1 * LABEL_SIZE)
            }
            LabelPlacement::Origin => Offset::ZERO,
        };
        output.push(PaintCommand::PushTransform {
            transform: CoreTransform::translation(origin),
        });
        for line in text.lines.iter() {
            for run in line.runs.iter() {
                output.push(PaintCommand::GlyphRun {
                    run: run.clone(),
                    color: INK,
                });
            }
        }
        output.push(PaintCommand::PopTransform);
        Rect::from_origin_size(origin, text.metrics.size)
    }
}
